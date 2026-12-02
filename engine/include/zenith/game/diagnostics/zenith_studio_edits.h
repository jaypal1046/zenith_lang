#ifndef ZENITH_STUDIO_EDITS_H
#define ZENITH_STUDIO_EDITS_H

#ifdef _WIN32
#include "../zenith_world.h"
#include <windows.h>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <map>
#include <sstream>

namespace zenith {

class StudioSceneEdits {
    using Entity = game::EntityId;
    using World = game::World;
    using Vec3 = physics::Vec3;
    struct Values {
        std::optional<Vec3> position;
        std::optional<float> intensity;
    };
    struct Draft {
        Entity entity;
        Values before, after;
    };
    using Records = std::map<std::pair<std::string, std::string>, Values>;
    static constexpr size_t MaxRecords = 4096;
    std::filesystem::path request, saved;
    std::string scene;
    std::map<std::string, Entity> startup;
    std::map<std::string, Draft> drafts;
    uint64_t acknowledged = 0;
    std::string message;

    static float* light(World& world, Entity entity) {
        if (auto* point = world.getPointLight3D(entity)) return &point->intensity;
        if (auto* sun = world.getDirectionalLight3D(entity)) return &sun->intensity;
        return nullptr;
    }

    static bool moveable(const World& world, Entity entity) {
        const auto* body = world.getRigidBody3D(entity);
        return world.getTransform3D(entity) && !world.getCharacter3D(entity) &&
               (!body || body->bodyType == physics::BodyType::Static);
    }

    static bool key(const std::string& name) {
        return !name.empty() && name.size() <= 240 &&
               std::none_of(name.begin(), name.end(), [](unsigned char c) { return c < 32 || c == 127; });
    }

    static bool readPosition(std::istream& input, Vec3& value) {
        return (input >> value.x >> value.y >> value.z) &&
               std::abs(value.x) <= 1000000 && std::abs(value.y) <= 1000000 && std::abs(value.z) <= 1000000;
    }

    static bool readIntensity(std::istream& input, float& value) {
        return (input >> value) && value >= 0 && value <= 1000;
    }

    static void apply(World& world, Entity entity, const Values& values) {
        if (!world.isAlive(entity)) return;
        if (values.position && moveable(world, entity)) {
            world.getTransform3D(entity)->position = *values.position;
            if (auto* body = world.getRigidBody3D(entity)) body->position = *values.position;
        }
        if (values.intensity) {
            if (auto* value = light(world, entity)) *value = *values.intensity;
        }
    }

    bool readSaved(Records& records) const {
        std::error_code ec;
        if (!std::filesystem::exists(saved, ec)) return !ec;
        if (std::filesystem::file_size(saved, ec) > 4 * 1024 * 1024 || ec) return false;
        std::ifstream file(saved);
        std::string line;
        if (!std::getline(file, line) || line != "ZENITH_SCENE_EDITS_V1") return false;
        while (std::getline(file, line)) {
            std::istringstream row(line);
            row.imbue(std::locale::classic());
            std::string sceneKey, entityKey, extra;
            unsigned fields;
            Vec3 position;
            float intensity;
            if (!(row >> std::quoted(sceneKey) >> std::quoted(entityKey) >> fields) ||
                !key(sceneKey) || !key(entityKey) || fields < 1 || fields > 3 ||
                ((fields & 1) && !readPosition(row, position)) ||
                ((fields & 2) && !readIntensity(row, intensity)) || (row >> extra) ||
                records.size() >= MaxRecords) return false;
            Values values;
            if (fields & 1) values.position = position;
            if (fields & 2) values.intensity = intensity;
            if (!records.emplace(std::make_pair(sceneKey, entityKey), values).second) return false;
        }
        return file.eof() && !file.bad();
    }

    bool save(World& world) const {
        auto lockPath = saved;
        lockPath += L".lock";
        const HANDLE lock = CreateFileW(lockPath.c_str(), GENERIC_WRITE | DELETE, 0, nullptr, CREATE_NEW,
                                       FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, nullptr);
        if (lock == INVALID_HANDLE_VALUE) return false;
        struct Lock { HANDLE handle; ~Lock() { CloseHandle(handle); } } guard{lock};
        Records records;
        if (!readSaved(records)) return false;
        for (const auto& [name, draft] : drafts) {
            if (!world.isAlive(draft.entity)) return false;
            auto& record = records[{scene, name}];
            if (draft.after.position) record.position = draft.after.position;
            if (draft.after.intensity) record.intensity = draft.after.intensity;
        }
        if (records.size() > MaxRecords) return false;
        auto temporary = saved;
        temporary += L".tmp";
        std::ofstream out(temporary, std::ios::trunc);
        out.imbue(std::locale::classic());
        out << std::setprecision(9) << "ZENITH_SCENE_EDITS_V1\n";
        for (const auto& [id, value] : records) {
            out << std::quoted(id.first) << '\t' << std::quoted(id.second) << '\t'
                << (value.position ? 1 : 0) + (value.intensity ? 2 : 0);
            if (const auto& p = value.position) out << '\t' << p->x << ' ' << p->y << ' ' << p->z;
            if (value.intensity) out << '\t' << *value.intensity;
            out << '\n';
        }
        out.close();
        if (out && MoveFileExW(temporary.c_str(), saved.c_str(), MOVEFILE_REPLACE_EXISTING)) return true;
        DeleteFileW(temporary.c_str());
        return false;
    }

public:
    void start(World& world, const std::string& name) {
        scene = name;
        startup.clear();
        drafts.clear();
        message.clear();
        acknowledged = 0;
        if (const auto* file = _wgetenv(L"ZENITH_STUDIO_SCENE"); file && *file)
            request = std::filesystem::path(file).parent_path() / "scene-request.tsv";
        if (const auto* file = _wgetenv(L"ZENITH_SCENE_EDITS"); file && *file) saved = file;
        else saved = "zenith.scene-edits.tsv";
        std::error_code ec;
        if (!key(scene) || (request.empty() && !std::filesystem::exists(saved, ec))) return;
        for (const auto entity : world.aliveEntities()) {
            const auto* label = world.getName(entity);
            if (!label || !key(label->value)) continue;
            auto [entry, inserted] = startup.emplace(label->value, entity);
            if (!inserted) entry->second = {};
        }
        Records records;
        if (!readSaved(records)) {
            message = "Could not read zenith.scene-edits.tsv.";
            std::cerr << "[Scene edits] " << message << '\n';
            return;
        }
        for (const auto& [id, values] : records) {
            const auto entry = startup.find(id.second);
            if (id.first == scene && entry != startup.end()) apply(world, entry->second, values);
        }
    }

    unsigned editable(World& world, Entity entity) const {
        const auto* label = world.getName(entity);
        if (request.empty() || !world.isAlive(entity) || !label) return 0;
        const auto entry = startup.find(label->value);
        if (entry == startup.end() || entry->second != entity) return 0;
        return (moveable(world, entity) ? 1 : 0) + (light(world, entity) ? 2 : 0);
    }

    void poll(World& world) {
        if (request.empty()) return;
        std::ifstream file(request, std::ios::binary);
        if (!file) return;
        char bytes[257]{};
        file.read(bytes, sizeof(bytes));
        const auto length = file.gcount();
        file.close();
        DeleteFileW(request.c_str());
        if (length >= sizeof(bytes)) return;
        std::istringstream input(std::string(bytes, static_cast<size_t>(length)));
        input.imbue(std::locale::classic());
        uint64_t sequence;
        std::string command, extra;
        if (!(input >> sequence >> command) || sequence <= acknowledged) return;
        acknowledged = sequence;
        if ((command == "save" || command == "discard") && !(input >> extra)) {
            if (drafts.empty()) message = "No live edits to apply.";
            else if (command == "save" && !save(world)) message = "Could not save scene edits. Check the project file and try again.";
            else {
                if (command == "discard")
                    for (const auto& item : drafts) apply(world, item.second.entity, item.second.before);
                drafts.clear();
                message = command == "save" ? "Saved scene edits." : "Reverted live edits.";
            }
            return;
        }
        Entity entity;
        Values values;
        Vec3 position;
        float intensity;
        const bool valid = (input >> entity.index >> entity.generation) &&
            ((command == "position" && readPosition(input, position) && (editable(world, entity) & 1)) ||
             (command == "intensity" && readIntensity(input, intensity) && (editable(world, entity) & 2))) &&
             !(input >> extra);
        if (!valid) { message = "Live edit rejected. Refresh the selection and check the value."; return; }
        const auto& name = world.getName(entity)->value;
        auto& draft = drafts[name];
        draft.entity = entity;
        if (command == "position") {
            if (!draft.before.position) draft.before.position = world.getTransform3D(entity)->position;
            draft.after.position = values.position = position;
        } else {
            if (!draft.before.intensity) draft.before.intensity = *light(world, entity);
            draft.after.intensity = values.intensity = intensity;
        }
        apply(world, entity, values);
        message = "Live edit applied. Save it with Apply to Scene.";
    }

    size_t pendingCount() const { return drafts.size(); }
    uint64_t reply() const { return acknowledged; }
    const std::string& status() const { return message; }
};

} // namespace zenith
#endif
#endif
