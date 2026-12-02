"""Export an armature and its meshes as a Zenith character model package."""

import argparse
from array import array
import math
from pathlib import Path
import re
import struct
import sys
import tempfile


def quoted(value):
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", " ").replace("\r", " ") + '"'


def numbers(values):
    return " ".join(format(value, ".9g") for value in values)


def write_bmp(path, width, height, channels, pixels):
    if not (1 <= width <= 4096 and 1 <= height <= 4096 and channels in (1, 3, 4)):
        raise ValueError("Expected a grayscale or RGB(A) image up to 4096 by 4096")
    stride = (width * 3 + 3) & ~3
    with path.open("wb") as output:
        output.write(struct.pack("<2sIHHI", b"BM", 54 + stride * height, 0, 0, 54))
        output.write(struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, stride * height, 0, 0, 0, 0))
        for y in range(height):
            row = bytearray(stride)
            for x in range(width):
                offset = (y * width + x) * channels
                for bgr in range(3):
                    value = pixels[offset + (2 - bgr if channels > 1 else 0)]
                    row[x * 3 + bgr] = round(max(0, min(1, value)) * 255)
            output.write(row)


def material_record(material, folder, index, images):
    name = material.name if material else "Default"
    color = tuple(material.diffuse_color[:3]) if material else (1, 1, 1)
    texture = ""
    if material and material.use_nodes:
        output = next((node for node in material.node_tree.nodes
                       if node.type == "OUTPUT_MATERIAL" and node.is_active_output), None)
        surface = output.inputs["Surface"].links if output else []
        if not surface or surface[0].from_node.type != "BSDF_PRINCIPLED":
            raise ValueError(f"{name}: connect a Principled BSDF to Material Output")
        base = surface[0].from_node.inputs["Base Color"]
        color = tuple(base.default_value[:3])
        if base.is_linked:
            node = base.links[0].from_node
            if node.type != "TEX_IMAGE" or not node.image or base.links[0].from_socket.name != "Color":
                raise ValueError(f"{name}: connect an Image Texture Color directly to Base Color")
            if node.inputs["Vector"].is_linked:
                source = node.inputs["Vector"].links[0]
                if source.from_node.type != "TEX_COORD" or source.from_socket.name != "UV":
                    raise ValueError(f"{name}: the image must use the active UV map")
            image = node.image
            if image.source not in {"FILE", "GENERATED"}:
                raise ValueError(f"{name}: unsupported image source for {image.name}")
            if image.name not in images:
                width, height = image.size
                if not (1 <= width <= 4096 and 1 <= height <= 4096):
                    raise ValueError(f"{name}: missing or oversized image {image.name} ({image.filepath})")
                pixels = array("f", [0]) * (width * height * image.channels)
                image.pixels.foreach_get(pixels)
                images[image.name] = f"texture_{len(images)}.bmp"
                write_bmp(folder / images[image.name], width, height, image.channels, pixels)
            texture = images[image.name]
            color = (1, 1, 1)
    return f"material part_{index} {quoted(name)} {numbers(color)} {quoted(texture)}\n", bool(texture)


def unique_name(name, used):
    label = re.sub(r"[^\w.-]", "_", name, flags=re.ASCII)[:100] or "unnamed"
    candidate = label
    suffix = 1
    while candidate in used:
        candidate = f"{label}_{suffix}"
        suffix += 1
    used.add(candidate)
    return candidate


def emit_mesh(meshes, armature, axis, joint_indices, folder):
    materials, images, weights = {}, {}, []
    with (folder / "mesh.obj").open("w", encoding="utf-8") as output:
        for obj in meshes:
            mesh = obj.data
            mesh.calc_loop_triangles()
            transform = axis @ armature.matrix_world.inverted() @ obj.matrix_world
            basis = transform.to_3x3()
            normal_transform = basis.inverted().transposed()
            mirrored = basis.determinant() < 0
            uv = next((layer for layer in mesh.uv_layers if layer.active_render), mesh.uv_layers.active)
            groups = {group.index: joint_indices[group.name] for group in obj.vertex_groups
                      if group.name in joint_indices}
            vertex_weights = {}
            previous_part = None
            for triangle in sorted(mesh.loop_triangles, key=lambda tri: tri.material_index):
                material = (obj.material_slots[triangle.material_index].material
                            if triangle.material_index < len(obj.material_slots) else None)
                key = material.name if material else None
                if key not in materials:
                    index = len(materials)
                    if index >= 256:
                        raise ValueError("The model exceeds 256 material slots")
                    record, textured = material_record(material, folder, index, images)
                    materials[key] = (index, record, textured)
                index, _, textured = materials[key]
                if textured and uv is None:
                    raise ValueError(f"{obj.name}: {key} needs a UV map")
                if previous_part != index:
                    output.write(f"g part_{index}\n")
                    previous_part = index
                loops = list(triangle.loops)
                if mirrored:
                    loops.reverse()
                face = []
                for loop_index in loops:
                    if len(weights) >= 333333:
                        raise ValueError("The model exceeds 111111 exported triangles")
                    loop = mesh.loops[loop_index]
                    vertex = mesh.vertices[loop.vertex_index]
                    if vertex.index not in vertex_weights:
                        influences = sorted(((groups[g.group], g.weight) for g in vertex.groups
                                             if g.group in groups and g.weight > 0),
                                            key=lambda influence: (-influence[1], influence[0]))[:4]
                        if not influences:
                            raise ValueError(f"{obj.name}: vertex {vertex.index} has no bone weight")
                        total = sum(weight for _, weight in influences)
                        vertex_weights[vertex.index] = tuple((bone, weight / total) for bone, weight in influences)
                    weights.append(vertex_weights[vertex.index])
                    position = transform @ vertex.co
                    normal = (normal_transform @ mesh.corner_normals[loop_index].vector).normalized()
                    texcoords = uv.data[loop_index].uv if uv else (0, 0)
                    output.write(f"v {numbers(position)}\nvt {numbers(texcoords)}\nvn {numbers(normal)}\n")
                    number = len(weights)
                    face.append(f"{number}/{number}/{number}")
                output.write("f " + " ".join(face) + "\n")
    if not weights:
        raise ValueError("The armature's meshes contain no triangles")
    return weights, [record for _, record, _ in materials.values()]


def emit_rig(path, bpy, armature, bones, joint_indices, axis, weights, actions):
    from itertools import groupby
    from mathutils import Matrix, Vector

    stage_root = sum(bone.parent is None for bone in bones) > 1
    positions = {bone.name: (axis @ bone.matrix_local).translation for bone in bones}
    bind_inverse = {bone.name: bone.matrix_local.inverted() for bone in bones}
    axis_inverse = axis.inverted()
    scene = bpy.context.scene
    animation = armature.animation_data
    fps = scene.render.fps / scene.render.fps_base
    record_count = 0
    with path.open("w", encoding="utf-8") as output:
        def emit(line):
            nonlocal record_count
            record_count += 1
            if record_count > 1000000:
                raise ValueError("The model exceeds one million animation records")
            output.write(line + "\n")

        names = set()
        if stage_root:
            emit(f"bone -1 0 0 0 {unique_name('ModelRoot', names)}")
        for bone in bones:
            parent = bone.parent
            local = positions[bone.name] - (positions[parent.name] if parent else Vector((0, 0, 0)))
            parent_index = joint_indices[parent.name] if parent else (0 if stage_root else -1)
            emit(f"bone {parent_index} {numbers(local)} {unique_name(bone.name, names)}")
        for influences, vertices in groupby(weights):
            count = sum(1 for _ in vertices)
            emit(f"weight {count} {len(influences)} " +
                 " ".join(f"{bone} {weight:.9g}" for bone, weight in influences))

        clips = set()
        for action, slot in actions:
            animation.action = action
            if slot is not None and hasattr(animation, "action_slot"):
                animation.action_slot = slot
            if hasattr(action, "slots") and len(action.slots) and animation.action_slot is None:
                raise ValueError(f"{action.name}: no action slot is bound to {armature.name}")
            first, last = action.frame_range
            duration = max((last - first) / fps, 1 / fps)
            if duration > 3600:
                raise ValueError(f"{action.name}: clip exceeds 3600 seconds")
            emit(f"clip {unique_name(action.name, clips)} {duration:.9g}")
            sample_count = math.ceil(last - first)
            for sample in range(sample_count + 1):
                frame = min(first + sample, last)
                scene.frame_set(math.floor(frame), subframe=frame - math.floor(frame))
                pose = armature.evaluated_get(bpy.context.evaluated_depsgraph_get()).pose.bones
                model_space = {}
                for bone in bones:
                    # Zenith stores translation-only bind transforms. Express Blender's
                    # deformation relative to an equivalent bind with identity rotation.
                    world = axis @ pose[bone.name].matrix @ bind_inverse[bone.name] @ axis_inverse
                    world @= Matrix.Translation(positions[bone.name])
                    parent = bone.parent
                    local = model_space[parent.name].inverted() @ world if parent else world
                    model_space[bone.name] = world
                    translation, rotation, scale = local.decompose()
                    reconstructed = rotation.to_matrix().to_4x4()
                    if any(abs(value - 1) > 0.001 for value in scale) or any(
                        abs(local[row][col] - reconstructed[row][col]) > 0.001
                        for row in range(3) for col in range(3)
                    ):
                        raise ValueError(f"{action.name}: bone {bone.name} uses animated scale or shear at frame {frame:g}")
                    bind = positions[bone.name] - (positions[parent.name] if parent else Vector((0, 0, 0)))
                    degrees = (math.degrees(value) for value in rotation.to_euler("XYZ"))
                    emit(f"key {joint_indices[bone.name]} {(frame - first) / fps:.9g} "
                         f"{numbers(translation - bind)} {numbers(degrees)}")
            emit("end")


def export(bpy, args):
    from mathutils import Matrix

    scene = bpy.context.scene
    armature = scene.objects.get(args.armature) if args.armature else bpy.context.view_layer.objects.active
    if not armature or armature.type != "ARMATURE":
        raise ValueError("Select an armature before saving, or pass --armature NAME")
    meshes = []
    for obj in scene.objects:
        if obj.type != "MESH":
            continue
        modifiers = [modifier for modifier in obj.modifiers if modifier.show_viewport]
        attached = [m for m in modifiers if m.type == "ARMATURE" and m.object == armature]
        if not attached:
            continue
        if len(modifiers) != 1 or obj.data.shape_keys:
            raise ValueError(f"{obj.name}: apply other modifiers and remove shape keys before exporting")
        if (not attached[0].use_vertex_groups or attached[0].use_bone_envelopes or
                attached[0].use_deform_preserve_volume or attached[0].vertex_group):
            raise ValueError(f"{obj.name}: use linear armature deformation with vertex groups and no modifier mask")
        meshes.append(obj)
    if not meshes:
        raise ValueError("No meshes use this armature")
    animation = armature.animation_data
    if not animation:
        raise ValueError("The armature has no animation data")
    if animation.use_tweak_mode:
        raise ValueError("Exit NLA Tweak Mode before exporting")
    previous_action = animation.action
    previous_slot = getattr(animation, "action_slot", None)
    known = {}
    for track in animation.nla_tracks:
        for strip in track.strips:
            if strip.action:
                known[strip.action.name] = (strip.action, getattr(strip, "action_slot", None))
    if previous_action:
        known[previous_action.name] = (previous_action, previous_slot)
    actions = []
    for name in dict.fromkeys(args.action or sorted(known)):
        if name in known:
            actions.append(known[name])
        else:
            action = bpy.data.actions.get(name)
            if not action:
                raise ValueError(f"Animation action not found: {name}")
            slots = [slot for slot in getattr(action, "slots", ()) if slot.target_id_type == "OBJECT"]
            if len(slots) > 1:
                raise ValueError(f"{name}: bind the character's action slot using an NLA strip first")
            actions.append((action, slots[0] if slots else None))
    if not 1 <= len(actions) <= 64:
        raise ValueError("Supply 1 to 64 actions using the armature or --action NAME")

    bones = sorted(armature.data.bones, key=lambda bone: (len(bone.parent_recursive), bone.name))
    root_offset = int(sum(bone.parent is None for bone in bones) > 1)
    if not 1 <= len(bones) + root_offset <= 256:
        raise ValueError("Expected 1 to 256 bones including any generated root")
    joint_indices = {bone.name: index + root_offset for index, bone in enumerate(bones)}
    axis = Matrix(((1, 0, 0, 0), (0, 0, 1, 0), (0, -1, 0, 0), (0, 0, 0, 1)))
    destination = args.out.resolve()
    if destination.exists() or not destination.parent.is_dir():
        raise ValueError("--out must name a new directory inside an existing folder")
    old_frame, old_subframe = scene.frame_current, scene.frame_subframe
    old_pose, old_nla = armature.data.pose_position, animation.use_nla
    with tempfile.TemporaryDirectory(dir=destination.parent) as staging:
        folder = Path(staging) / "model"
        folder.mkdir()
        try:
            armature.data.pose_position = "POSE"
            animation.use_nla = False
            weights, materials = emit_mesh(meshes, armature, axis, joint_indices, folder)
            emit_rig(folder / "animation.zanim", bpy, armature, bones, joint_indices, axis, weights, actions)
            manifest = 'zenith-model 1\nmesh "mesh.obj"\nrig "animation.zanim"\n' + "".join(materials)
            (folder / f"{destination.name}.zmodel").write_text(manifest, encoding="utf-8")
            for name in ("mesh.obj", "animation.zanim"):
                if (folder / name).stat().st_size > 32 * 1024 * 1024:
                    raise ValueError(f"The exported {name} exceeds Zenith's 32 MiB size limit")
            folder.rename(destination)
        finally:
            animation.action = previous_action
            if previous_slot is not None and hasattr(animation, "action_slot"):
                animation.action_slot = previous_slot
            animation.use_nla = old_nla
            armature.data.pose_position = old_pose
            scene.frame_set(old_frame, subframe=old_subframe)
    print("Exported", destination / f"{destination.name}.zmodel")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path, help="New directory for the exported character")
    parser.add_argument("--armature", help="Armature object name, defaults to the active object")
    parser.add_argument("--action", action="append", help="Action name, repeat for multiple clips")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:])
    import bpy
    export(bpy, args)


if __name__ == "__main__":
    main()
