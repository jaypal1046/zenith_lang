#include "zenith/game/zenith_animation3d.h"
#include <cassert>
#include <iostream>

int main() {
    using namespace zenith;
    MeshData mesh;
    mesh.vertices = {{2, 0, 0, 0.25f, 0.5f, 1, 0, 0},
                     {2, 1, 0, 0.5f, 0.5f, 1, 0, 0},
                     {2, 0, 1, 0.5f, 0.75f, 1, 0, 0}};
    const std::string rigText =
        "bone -1 0 0 0 Root\n"
        "bone 0 1 0 0\n"
        "weight 3 2 0 0.5 1 0.5\n"
        "clip swing 2\n"
        "key 1 0 0 0 0 0 0 0\n"
        "key 1 1 0 0 0 0 0 90\n"
        "key 1 2 0 0 0 0 0 0\n"
        "end\n"
        "clip shift 1\n"
        "key 0 0 4 0 0 0 0 0\n"
        "end\n";
    std::string error;
    std::istringstream input(rigText);
    auto rig = animation3d::load(input, mesh, error);
    assert(rig && error.empty());
    animation3d::Animator animator(rig);
    auto vertex = [&] { return animator.geometry().vertices.front(); };
    auto near = [](float a, float b) { return std::fabs(a - b) < 0.001f; };
    assert(rig->bones[0].name == "Root" && rig->bones[1].name.empty());
    assert(near(animator.modelPose()[1].translation.x, 1));
    animation3d::Animator preview(animator.rig());
    assert(preview.preview(nullptr, 0, 0, {0, 0, 90}));
    assert(near(preview.modelPose()[1].translation.x, 0) && near(preview.modelPose()[1].translation.y, 1));
    assert(near(preview.geometry().vertices.front().y, 2) && near(vertex().y, 0));
    assert(preview.preview(&rig->clips[0], 1, 1, {0, 0, -90}));
    assert(near(preview.geometry().vertices.front().x, 2));
    assert(preview.preview(&rig->clips[0], 1, 1, {}));
    assert(near(preview.geometry().vertices.front().x, 1.5f) && !animator.currentClip());
    assert(!animator.playing() && !animator.play("missing", true, 0));
    assert(animator.play("swing", true, 0));
    animator.update(0.5f);
    assert(near(vertex().x, 1.85355f) && near(vertex().y, 0.35355f));
    animator.update(0.5f);
    const auto raised = vertex();
    assert(near(raised.x, 1.5f) && near(raised.y, 0.5f));
    assert(near(raised.nx, 0.7071f) && near(raised.ny, 0.7071f));
    assert(raised.u == 0.25f && raised.v == 0.5f && mesh.vertices.front().x == 2);
    auto independent = animator;
    independent.update(1);
    assert(near(independent.geometry().vertices.front().x, 2) && near(vertex().x, 1.5f));

    assert(animator.play("shift", false, 0.5f));
    assert(near(vertex().x, raised.x));
    animator.update(0.25f);
    assert(near(vertex().x, 3.85355f) && near(vertex().y, 0.35355f));
    const auto midBlend = vertex();
    assert(animator.play("swing", false, 0.5f));
    assert(near(vertex().x, midBlend.x) && near(vertex().y, midBlend.y));
    animator.update(2.5f);
    assert(!animator.playing() && near(vertex().x, 2.0f) && near(vertex().y, 0.0f));

    std::string badWeights = rigText;
    badWeights.replace(badWeights.find("weight 3"), 8, "weight 2");
    std::istringstream uncovered(badWeights);
    assert(!animation3d::load(uncovered, mesh, error) && error.find("cover") != std::string::npos);
    std::istringstream cyclic("bone -1 0 0 0\nbone 1 0 0 0\n");
    assert(!animation3d::load(cyclic, mesh, error) && error.find("parent") != std::string::npos);
    std::istringstream duplicate("bone -1 0 0 0 Root\nbone 0 1 0 0 Root\n");
    assert(!animation3d::load(duplicate, mesh, error) && error.find("duplicate bone name") != std::string::npos);
    std::cout << "PASS: 3D rig import, weighted position/normal skinning, looping, one-shot and interrupted transitions\n";
}
