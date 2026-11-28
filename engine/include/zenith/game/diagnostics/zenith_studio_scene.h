#ifndef ZENITH_STUDIO_SCENE_H
#define ZENITH_STUDIO_SCENE_H

#ifdef _WIN32
#include "../zenith_world.h"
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
        if (!_wgetenv(L"ZENITH_STUDIO_PARENT")) return;
        if (const auto* path = _wgetenv(L"ZENITH_STUDIO_SCENE"); path && *path) {
            destination = path;
            temporary = destination;
            temporary += L".tmp";
        }
    }

    void publish(const game::World& world, const std::string& name) {
        if (destination.empty()) return;
        const auto now = std::chrono::steady_clock::now();
        if (now < nextUpdate) return;
        nextUpdate = now + std::chrono::milliseconds(150);

        std::ofstream out(temporary, std::ios::binary | std::ios::trunc);
        if (!out) return;
        out.imbue(std::locale::classic());
        out << "ZENITH_SCENE_V1\t" << world.entityCount() << '\t';
        writeText(out, name);
        out << '\n';

        for (const auto entity : world.aliveEntities(1024)) {
            writeId(out, entity);
            out << '\t';
            writeId(out, world.parentOf(entity));
            out << '\t';
            if (const auto* label = world.getName(entity)) writeText(out, label->value);
            const auto* mesh = world.getMeshRenderer3D(entity);
            const auto* character = world.getCharacter3D(entity);
            const auto* body = world.getRigidBody3D(entity);
            const auto* pose3D = world.getTransform3D(entity);
            const auto* pose2D = world.getTransform2D(entity);
            out << '\t' << (character ? "Character 3D" : mesh ? "Mesh" :
                world.getCamera3D(entity) ? "Camera 3D" : world.getCamera2D(entity) ? "Camera 2D" :
                world.getDirectionalLight3D(entity) || world.getPointLight3D(entity) ? "Light" :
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
            out << '\n';
        }
        out.close();
        if (out) MoveFileExW(temporary.c_str(), destination.c_str(), MOVEFILE_REPLACE_EXISTING);
    }

private:
    std::filesystem::path destination;
    std::filesystem::path temporary;
    std::chrono::steady_clock::time_point nextUpdate;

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
