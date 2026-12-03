#ifndef ZENITH_STUDIO_SCENE_H
#define ZENITH_STUDIO_SCENE_H

#ifdef _WIN32
#include "../zenith_world.h"
#include "../rendering/zenith_world_renderer3d.h"
#include "zenith_studio_edits.h"
#include <windows.h>
#include <chrono>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <locale>
#include <ostream>

namespace zenith {

class StudioSceneSnapshot {
public:
    StudioSceneSnapshot() {
        if (const auto* path = _wgetenv(L"ZENITH_STUDIO_SCENE"); path && *path) {
            destination = path;
            temporary = destination;
            temporary += L".tmp";
        }
    }

    void publish(game::World& world, const std::string& name, const StudioSceneEdits& edits) {
        if (destination.empty()) return;
        const auto now = std::chrono::steady_clock::now();
        if (now < nextUpdate) return;
        nextUpdate = now + std::chrono::milliseconds(150);

        std::ofstream out(temporary, std::ios::binary | std::ios::trunc);
        if (!out) return;
        out.imbue(std::locale::classic());
        out << "ZENITH_SCENE_V3\t" << world.entityCount() << '\t'
            << edits.pendingCount() << '\t' << edits.reply() << '\t';
        writeText(out, name);
        out << '\t';
        writeText(out, edits.status());
        out << '\t' << edits.undoCount() << '\t' << edits.redoCount() << '\n';

        const auto entities = world.aliveEntities(1024);
        std::vector<size_t> meshCounts;
        for (const auto entity : entities) {
            const auto* mesh = world.getMeshRenderer3D(entity);
            if (mesh && mesh->mesh && mesh->visible)
                meshCounts.push_back(mesh->mesh->geometry.vertices.size() / 3);
        }
        size_t low = 0, high = MaxMeshFaces + 1;
        while (low + 1 < high) {
            const auto candidate = (low + high) / 2;
            size_t total = 0;
            for (const auto count : meshCounts) total += std::min(count, candidate);
            if (total <= 12000) low = candidate;
            else high = candidate;
        }
        for (const auto entity : entities) {
            writeId(out, entity);
            out << '\t';
            writeId(out, world.parentOf(entity));
            out << '\t';
            if (const auto* label = world.getName(entity)) writeText(out, label->value);
            const auto* mesh = world.getMeshRenderer3D(entity);
            const auto* character = world.getCharacter3D(entity);
            const auto* body = world.getRigidBody3D(entity);
            const auto* sun = world.getDirectionalLight3D(entity);
            const auto* lamp = world.getPointLight3D(entity);
            const auto* pose3D = world.getTransform3D(entity);
            const auto* pose2D = world.getTransform2D(entity);
            out << '\t' << (character ? "Character 3D" : mesh ? "Mesh" :
                world.getCamera3D(entity) ? "Camera 3D" : world.getCamera2D(entity) ? "Camera 2D" :
                sun ? "Directional Light" : lamp ? "Point Light" :
                world.getSpriteRenderer2D(entity) ? "Sprite" : pose3D ? "Entity 3D" : pose2D ? "Entity 2D" : "Entity");
            out << '\t';
            if (pose3D) {
                writeVector(out, pose3D->position);
                out << '\t';
                writeVector(out, pose3D->rotation);
                out << '\t';
                writeVector(out, pose3D->scale);
            } else if (pose2D) {
                out << pose2D->position.x << ' ' << pose2D->position.y << '\t' << pose2D->rotation
                    << '\t' << pose2D->scale.x << ' ' << pose2D->scale.y;
            } else {
                out << "\t\t";
            }
            out << '\t';
            if (body) writeVector(out, body->velocity);
            out << '\t';
            if (body) out << (body->isGrounded ? "Yes" : "No");
            out << '\t';
            if (mesh && mesh->animator && mesh->animator->currentClip()) {
                writeText(out, mesh->animator->currentClip()->name);
                out << '\t' << mesh->animator->clipTime() << '\t' << mesh->animator->blendProgress();
            } else {
                out << "\t\t";
            }
            out << '\t' << edits.editable(world, entity) << '\t';
            if (lamp) out << lamp->intensity;
            else if (sun) out << sun->intensity;
            out << '\t';
            if (mesh && mesh->mesh && mesh->visible) writeMesh(out, *mesh, low);
            else out << "\t\t";
            if (sun || lamp) {
                const auto color = WorldRenderer3D::parseColor(sun ? sun->color : lamp->color);
                out << '\t' << color.r << ' ' << color.g << ' ' << color.b << '\t';
                if (sun) writeVector(out, sun->direction);
                out << '\t';
                if (lamp) out << lamp->range;
                out << '\t' << (sun ? sun->enabled : lamp->enabled);
            } else {
                out << "\t\t\t\t";
            }
            if (mesh) {
                const auto color = WorldRenderer3D::parseColor(mesh->tint);
                out << '\t' << color.r << ' ' << color.g << ' ' << color.b << '\t' << mesh->visible;
            } else {
                out << "\t\t";
            }
            out << '\t';
            if (const auto* sid = world.getStableId(entity)) writeText(out, sid->value);
            out << '\t';
            if (mesh) writeText(out, mesh->meshHandle.path);
            out << '\t';
            if (mesh) writeText(out, mesh->texturePath);
            out << '\t';
            if (mesh) writeText(out, mesh->materialHandle.path);
            out << '\t';
            if (const auto* box = world.getBoxCollider3D(entity)) {
                out << "box\t";
                writeVector(out, box->offset);
                out << '\t';
                writeVector(out, box->size);
                out << '\t' << box->isTrigger << '\t' << box->enabled;
            } else if (const auto* sphere = world.getSphereCollider3D(entity)) {
                out << "sphere\t";
                writeVector(out, sphere->offset);
                out << '\t' << sphere->radius << ' ' << sphere->radius << ' ' << sphere->radius
                    << '\t' << sphere->isTrigger << '\t' << sphere->enabled;
            } else if (const auto* capsule = world.getCapsuleCollider3D(entity)) {
                out << "capsule\t";
                writeVector(out, capsule->offset);
                out << '\t' << capsule->radius << ' ' << capsule->height << ' ' << capsule->radius
                    << '\t' << capsule->isTrigger << '\t' << capsule->enabled;
            } else {
                out << "\t\t\t\t";
            }
            out << '\t';
            if (const auto* cam = world.getCamera3D(entity)) {
                out << cam->fov << '\t' << cam->nearClip << '\t' << cam->farClip << '\t' << cam->primary;
            } else {
                out << "\t\t\t";
            }
            out << '\n';
        }
        for (auto entry = bounds.begin(); entry != bounds.end();) {
            if (entry->second.asset.expired()) entry = bounds.erase(entry);
            else ++entry;
        }
        out.close();
        if (out) MoveFileExW(temporary.c_str(), destination.c_str(), MOVEFILE_REPLACE_EXISTING);
    }

private:
    std::filesystem::path destination;
    std::filesystem::path temporary;
    std::chrono::steady_clock::time_point nextUpdate;
    static constexpr size_t MaxMeshFaces = 2048;
    // Nine 16-bit coordinates relative to the bounds, then three 8-bit material channels.
    static constexpr size_t FaceWidth = 42;
    struct Bounds {
        std::weak_ptr<resource::MeshAsset> asset;
        int version = -1;
        physics::Vec3 low, high;
        std::string faces;
    };
    std::unordered_map<const resource::MeshAsset*, Bounds> bounds;

    static void appendHex(std::string& result, unsigned value, int digits) {
        constexpr char hex[] = "0123456789abcdef";
        for (int i = digits - 1; i >= 0; --i) result += hex[(value >> (4 * i)) & 15];
    }

    void writeMesh(std::ostream& out, const game::MeshRenderer3D& mesh, size_t limit) {
        const auto& asset = mesh.mesh;
        const auto& vertices = asset->geometry.vertices;
        if (vertices.empty()) return;
        auto& entry = bounds[asset.get()];
        if (entry.asset.expired() || entry.version != asset->version) {
            entry = {asset, asset->version, {vertices[0].x, vertices[0].y, vertices[0].z},
                     {vertices[0].x, vertices[0].y, vertices[0].z}};
            for (const auto& vertex : vertices) {
                entry.low = {std::min(entry.low.x, vertex.x), std::min(entry.low.y, vertex.y), std::min(entry.low.z, vertex.z)};
                entry.high = {std::max(entry.high.x, vertex.x), std::max(entry.high.y, vertex.y), std::max(entry.high.z, vertex.z)};
            }
            const auto coordinate = [&](float value, float low, float high) {
                const auto fraction = high == low ? 0.0f : (value - low) / (high - low);
                appendHex(entry.faces, static_cast<unsigned>(std::lround(std::clamp(fraction, 0.0f, 1.0f) * 65535)), 4);
            };
            const auto count = vertices.size() / 3;
            const auto sampled = std::min(count, MaxMeshFaces);
            entry.faces.reserve(sampled * FaceWidth);
            const auto& parts = asset->geometry.parts;
            size_t part = 0;
            for (size_t i = 0; i < sampled; ++i) {
                const size_t first = i * count / sampled * 3;
                for (size_t at = first; at < first + 3; ++at) {
                    const auto& v = vertices[at];
                    coordinate(v.x, entry.low.x, entry.high.x);
                    coordinate(v.y, entry.low.y, entry.high.y);
                    coordinate(v.z, entry.low.z, entry.high.z);
                }
                while (part < parts.size() && first >= parts[part].first + parts[part].count) ++part;
                const auto color = asset->rig && part < parts.size() && first >= parts[part].first
                    ? parts[part].color : std::array<float, 3>{1, 1, 1};
                for (const auto channel : color)
                    appendHex(entry.faces, static_cast<unsigned>(std::lround(std::clamp(channel, 0.0f, 1.0f) * 255)), 2);
            }
        }
        writeVector(out, entry.low);
        out << ' ';
        writeVector(out, entry.high);
        const auto tint = WorldRenderer3D::parseColor(mesh.tint);
        out << '\t' << tint.r << ' ' << tint.g << ' ' << tint.b << '\t';
        const auto count = entry.faces.size() / FaceWidth;
        const auto sampled = std::min(count, limit);
        if (sampled == count) out << entry.faces;
        else for (size_t i = 0; i < sampled; ++i)
            out.write(entry.faces.data() + (i * count / sampled) * FaceWidth, FaceWidth);
    }

    static void writeId(std::ostream& out, game::EntityId id) {
        out << id.index << ':' << id.generation;
    }

    static void writeVector(std::ostream& out, const physics::Vec3& v) {
        out << v.x << ' ' << v.y << ' ' << v.z;
    }

    static void writeText(std::ostream& out, const std::string& text) {
        size_t size = std::min<size_t>(text.size(), 240);
        while (size < text.size() && size > 0 && (static_cast<unsigned char>(text[size]) & 0xc0) == 0x80) --size;
        for (size_t i = 0; i < size; ++i) {
            const auto ch = static_cast<unsigned char>(text[i]);
            out.put(ch < 32 || ch == 127 ? ' ' : text[i]);
        }
    }
};

} // namespace zenith
#endif
#endif
