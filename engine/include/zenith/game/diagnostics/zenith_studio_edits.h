#ifndef ZENITH_STUDIO_EDITS_H
#define ZENITH_STUDIO_EDITS_H

#ifdef _WIN32
#include "../zenith_world.h"
#include <windows.h>
#include <cctype>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <map>
#include <set>
#include <sstream>
#include <tuple>

namespace zenith {

class StudioSceneEdits {
    using Entity = game::EntityId;
    using World = game::World;
    using Vec3 = physics::Vec3;
    using NamedEntity = std::pair<std::string, size_t>;
    struct CreatedEntity {
        std::string type, asset;
    };
    struct LightSettings {
        std::string color = "#FFFFFF";
        bool enabled = true;
        std::optional<float> range;
    };
    struct MeshSettings {
        std::string tint = "#FFFFFF";
        bool visible = true;
    };
    struct ColliderSettings {
        std::string type;
        Vec3 offset{0.0f, 0.0f, 0.0f};
        Vec3 size{1.0f, 1.0f, 1.0f};
        bool isTrigger = false;
        bool enabled = true;
    };
    struct CameraSettings {
        float fov = 60.0f;
        float nearClip = 0.1f;
        float farClip = 1000.0f;
        bool primary = false;
    };
    struct Values {
        std::optional<std::string> name;
        std::optional<std::string> sourceName;
        std::optional<size_t> sourceOrder;
        std::optional<Vec3> sourcePos;
        std::optional<Vec3> position;
        std::optional<float> intensity;
        std::optional<Vec3> rotation;
        std::optional<Vec3> scale;
        std::optional<Vec3> direction;
        std::optional<LightSettings> light;
        std::optional<MeshSettings> mesh;
        std::optional<std::string> meshAsset;
        std::optional<std::string> textureAsset;
        std::optional<std::string> materialAsset;
        std::optional<ColliderSettings> collider;
        std::optional<CameraSettings> camera;
        std::optional<std::string> parent;
        std::optional<CreatedEntity> created;
        std::optional<std::string> instanceSource;
        std::optional<std::string> instanceNode;
        std::optional<std::string> instanceRoot;
        bool removeCollider = false;
        bool deleted = false;
    };
    struct PrefabNode {
        std::string nodeId;
        std::string parentNode;
        Values values;
    };
    struct Draft {
        Entity entity;
        Values before, after;
        std::optional<Entity> originalParent;
        Entity deletedBackup{};
        std::string deletedParentId;
    };
    struct BranchNode {
        std::string key;
        std::string parentKey;
        Entity backup{};
        std::optional<NamedEntity> source;
        std::optional<Draft> draft;
    };
    struct ReparentEntry {
        std::string key;
        std::optional<Draft> previous;
        Draft next;
        Entity oldParent{};
        std::optional<std::string> beforeParent;
        std::string afterParent;
    };
    enum class BranchOp { None, Delete, Duplicate, Reparent };
    struct Change {
        std::string key;
        std::optional<Draft> previous;
        Draft next;
        Values before, after;
        Entity oldParent;
        uint64_t drag = 0;
        BranchOp branchOp = BranchOp::None;
        std::vector<BranchNode> branch;
        std::vector<ReparentEntry> reparents;
        std::string prevPrimaryCameraId;
    };
    using Records = std::map<std::pair<std::string, std::string>, Values>;
    static constexpr size_t MaxRecords = 4096;
    std::filesystem::path request, saved;
    std::string scene;
    std::map<std::string, Entity> byId;
    std::map<std::string, NamedEntity> sourceOf;
    std::map<std::string, Vec3> sourcePosOf;
    std::map<std::string, std::tuple<std::string, std::string, std::string>> instanceMeta;
    std::set<std::string> usedIds;
    std::map<std::string, Draft> drafts;
    std::vector<Change> undo, redo;
    World graveyard;
    uint64_t acknowledged = 0;
    std::string message;

    static float* light(World& world, Entity entity) {
        if (auto* point = world.getPointLight3D(entity)) return &point->intensity;
        if (auto* sun = world.getDirectionalLight3D(entity)) return &sun->intensity;
        return nullptr;
    }

    static std::optional<LightSettings> lightSettings(const World& world, Entity entity) {
        if (const auto* point = world.getPointLight3D(entity)) return LightSettings{point->color, point->enabled, point->range};
        if (const auto* sun = world.getDirectionalLight3D(entity)) return LightSettings{sun->color, sun->enabled, std::nullopt};
        return std::nullopt;
    }

    static bool moveable(const World& world, Entity entity) {
        const auto* body = world.getRigidBody3D(entity);
        return world.getTransform3D(entity) && !world.getCharacter3D(entity) &&
               (!body || body->bodyType == physics::BodyType::Static);
    }

    static bool rotatable(const World& world, Entity entity) {
        // The physics engine keeps these colliders axis-aligned.
        return moveable(world, entity) && !world.getBoxCollider3D(entity) && !world.getCapsuleCollider3D(entity) &&
            !world.getDirectionalLight3D(entity);
    }

    static bool validScale(const Vec3& value) {
        for (const auto axis : {value.x, value.y, value.z})
            if (!(std::abs(axis) >= 0.001f && std::abs(axis) <= 10000.0f)) return false;
        return true;
    }

    static bool hasMesh(const game::MeshRenderer3D* mesh) {
        return mesh && mesh->mesh && !mesh->mesh->geometry.vertices.empty();
    }

    static bool scalable(const World& world, Entity entity) {
        return moveable(world, entity) && validScale(world.getTransform3D(entity)->scale) &&
            !world.getSphereCollider3D(entity) && !world.getCapsuleCollider3D(entity) &&
            !world.getDirectionalLight3D(entity) && !world.getPointLight3D(entity);
    }

    static std::string slugify(const std::string& name, size_t occurrence) {
        std::string base;
        bool underscore = false;
        for (unsigned char ch : name) {
            if (std::isalnum(ch)) {
                base += static_cast<char>(std::tolower(ch));
                underscore = false;
            } else if (!base.empty() && !underscore) {
                base += '_';
                underscore = true;
            }
        }
        while (!base.empty() && base.back() == '_') base.pop_back();
        if (base.empty()) base = "entity";
        if (occurrence > 0) base += "_" + std::to_string(occurrence);
        if (base.size() > 220) base.resize(220);
        return base;
    }

    static std::string makeSignatureStableId(const World& world, Entity entity, const std::string& name, std::set<std::string>& used) {
        uint64_t h = 14695981039346656037ULL;
        auto mix = [&](uint64_t v) {
            h ^= v;
            h *= 1099511628211ULL;
        };
        auto mixFloat = [&](float f) {
            int32_t q = static_cast<int32_t>(std::llround(static_cast<double>(f) * 1000.0));
            mix(static_cast<uint32_t>(q));
        };
        if (const auto* tr = world.getTransform3D(entity)) {
            mixFloat(tr->position.x); mixFloat(tr->position.y); mixFloat(tr->position.z);
            mixFloat(tr->rotation.x); mixFloat(tr->rotation.y); mixFloat(tr->rotation.z);
            mixFloat(tr->scale.x); mixFloat(tr->scale.y); mixFloat(tr->scale.z);
        }
        if (const auto* m = world.getMeshRenderer3D(entity)) {
            for (unsigned char c : m->meshHandle.path) mix(c);
        }
        if (world.getPointLight3D(entity)) mix(0x706f696eULL);
        if (world.getDirectionalLight3D(entity)) mix(0x73756eULL);
        char hex[17]{};
        std::snprintf(hex, sizeof(hex), "%08x", static_cast<unsigned>(h & 0xffffffffu));
        const std::string base = slugify(name, 0) + "_" + hex;
        std::string candidate = base;
        size_t suffix = 2;
        while (used.count(candidate)) {
            candidate = base + "_" + std::to_string(suffix++);
        }
        used.insert(candidate);
        return candidate;
    }

    static std::string makeStableId(const std::string& name, size_t occurrence, std::set<std::string>& used) {
        const std::string base = slugify(name, occurrence);
        std::string candidate = base;
        size_t suffix = 2;
        while (used.count(candidate)) {
            candidate = base + "_" + std::to_string(suffix++);
        }
        used.insert(candidate);
        return candidate;
    }

    static std::string makeCopyName(const World& world, const std::string& baseName) {
        auto exists = [&](const std::string& candidate) {
            for (const auto entity : world.aliveEntities()) {
                if (const auto* label = world.getName(entity); label && label->value == candidate) return true;
            }
            return false;
        };
        std::string first = baseName + " Copy";
        if (first.size() <= 240 && !exists(first)) return first;
        for (size_t i = 2; i <= 1024; ++i) {
            std::string candidate = baseName + " Copy " + std::to_string(i);
            if (candidate.size() > 240) candidate.resize(240);
            if (!exists(candidate)) return candidate;
        }
        return baseName;
    }

    std::optional<std::string> identity(const World& world, Entity entity) const {
        if (!world.isAlive(entity)) return std::nullopt;
        const auto* sid = world.getStableId(entity);
        if (!sid || !key(sid->value)) return std::nullopt;
        const auto it = byId.find(sid->value);
        if (it != byId.end() && it->second == entity) return sid->value;
        return std::nullopt;
    }

    Entity resolve(const World& world, const std::string& stableId) const {
        if (stableId.empty()) return {};
        const auto it = byId.find(stableId);
        if (it == byId.end()) return {};
        return world.isAlive(it->second) ? it->second : Entity{};
    }

    static bool reparentable(const World& world, Entity entity) {
        return world.getTransform3D(entity) && !world.getRigidBody3D(entity) && !world.getCharacter3D(entity) &&
            !world.getBoxCollider3D(entity) && !world.getSphereCollider3D(entity) && !world.getCapsuleCollider3D(entity);
    }

    static bool reparentableBranch(const World& world, Entity root) {
        std::vector<Entity> branch{root};
        for (size_t i = 0; i < branch.size(); ++i) {
            if (!reparentable(world, branch[i])) return false;
            const auto children = world.childrenOf(branch[i]);
            branch.insert(branch.end(), children.begin(), children.end());
        }
        return true;
    }

    static bool attach(World& world, Entity child, Entity parent) {
        if (parent.index != 0) return world.setParent(child, parent);
        return world.parentOf(child).index == 0 || world.clearParent(child);
    }

    static bool key(const std::string& name) {
        return !name.empty() && name.size() <= 240 &&
               std::none_of(name.begin(), name.end(), [](unsigned char c) { return c < 32 || c == 127; });
    }

    static bool validAssetPath(const std::string& asset) {
        if (!key(asset)) return false;
        try {
            const auto path = std::filesystem::u8path(asset);
            return !path.has_root_path() && std::none_of(path.begin(), path.end(), [](const auto& part) { return part == ".."; });
        } catch (const std::filesystem::filesystem_error&) { return false; }
    }

    static bool validReusableScenePath(const std::string& asset) {
        if (!validAssetPath(asset)) return false;
        auto lower = asset;
        std::transform(lower.begin(), lower.end(), lower.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        return lower.size() > 11 && lower.compare(lower.size() - 11, 11, ".zscene.zen") == 0;
    }

    std::filesystem::path projectRootPath() const {
        return std::filesystem::canonical(std::filesystem::absolute(saved).parent_path());
    }

    static bool validCreation(const CreatedEntity& value) {
        if (value.type == "mesh") return validAssetPath(value.asset);
        return value.asset.empty() && (value.type == "empty" || value.type == "point" || value.type == "sun" || value.type == "camera");
    }

    static bool readCreation(std::istream& row, CreatedEntity& value) {
        if (!(row >> value.type >> std::quoted(value.asset))) return false;
        return validCreation(value);
    }

    std::string resolveProjectMeshAsset(const game::MeshRenderer3D* renderer) const {
        if (!renderer || renderer->meshHandle.path.empty()) return "";
        return toProjectRelativeAsset(renderer->meshHandle.path, {".obj", ".zmodel"});
    }

    std::string toProjectRelativeAsset(const std::string& rawPath, std::initializer_list<const char*> exts) const {
        if (rawPath.empty()) return "";
        try {
            const auto root = projectRootPath();
            const auto asset = std::filesystem::canonical(std::filesystem::u8path(rawPath));
            const auto relative = asset.lexically_relative(root);
            if (relative.empty() || relative.begin()->native() == L"..") return "";
            auto ext = relative.extension().u8string();
            std::transform(ext.begin(), ext.end(), ext.begin(), [](unsigned char c) { return std::tolower(c); });
            if (exts.size() > 0 && std::find(exts.begin(), exts.end(), ext) == exts.end()) return "";
            return relative.generic_u8string();
        } catch (...) {
            return "";
        }
    }

    bool resolveValidatedProjectAsset(const std::string& relPath, std::initializer_list<const char*> exts, std::filesystem::path& outFull) const {
        if (!validAssetPath(relPath)) return false;
        try {
            const auto root = projectRootPath();
            const auto asset = std::filesystem::canonical(root / std::filesystem::u8path(relPath));
            const auto relative = asset.lexically_relative(root);
            if (relative.empty() || relative.begin()->native() == L"..") return false;
            auto ext = relative.extension().u8string();
            std::transform(ext.begin(), ext.end(), ext.begin(), [](unsigned char c) { return std::tolower(c); });
            if (exts.size() > 0 && std::find(exts.begin(), exts.end(), ext) == exts.end()) return false;
            outFull = asset;
            return true;
        } catch (...) {
            return false;
        }
    }

    Entity create(World& world, const std::string& stableId, const std::string& name, const CreatedEntity& value) {
        if (!key(stableId) || !key(name) || byId.count(stableId)) return {};
        if (!validCreation(value)) return {};
        std::shared_ptr<resource::MeshAsset> mesh;
        resource::AssetHandle handle;
        if (value.type == "mesh") {
            try {
                const auto root = std::filesystem::canonical(std::filesystem::absolute(saved).parent_path());
                const auto asset = std::filesystem::canonical(root / std::filesystem::u8path(value.asset));
                const auto relative = asset.lexically_relative(root);
                if (relative.empty() || relative.begin()->native() == L"..") return {};
                auto extension = relative.extension().u8string();
                std::transform(extension.begin(), extension.end(), extension.begin(), [](unsigned char c) { return std::tolower(c); });
                if (extension != ".obj" && extension != ".zmodel") return {};
                auto& resources = resource::ResourceManager::getInstance();
                handle = resources.loadMeshHandle(asset.u8string());
                mesh = resources.loadMesh(handle);
                if (!mesh || mesh->geometry.vertices.empty()) return {};
            } catch (const std::exception& error) {
                std::cerr << "[Scene edits] " << error.what() << '\n';
                return {};
            }
        }
        const auto entity = world.createEntity(name);
        world.setStableId(entity, stableId);
        world.addTransform3D(entity);
        if (mesh) {
            auto& renderer = world.addMeshRenderer3D(entity);
            renderer.meshHandle = handle;
            renderer.mesh = std::move(mesh);
            if (renderer.mesh->rig) renderer.animator.emplace(renderer.mesh->rig);
        } else if (value.type == "point") {
            world.addPointLight3D(entity);
        } else if (value.type == "sun") {
            world.addDirectionalLight3D(entity);
        } else if (value.type == "camera") {
            world.addCamera3D(entity);
        }
        usedIds.insert(stableId);
        byId.emplace(stableId, entity);
        return entity;
    }

    static bool validVec3Range(const Vec3& value) {
        return std::isfinite(value.x) && std::isfinite(value.y) && std::isfinite(value.z) &&
               std::abs(value.x) <= 1000000 && std::abs(value.y) <= 1000000 && std::abs(value.z) <= 1000000;
    }

    static bool readPosition(std::istream& input, Vec3& value) {
        return (input >> value.x >> value.y >> value.z) && validVec3Range(value);
    }

    static bool readIntensity(std::istream& input, float& value) {
        return (input >> value) && std::isfinite(value) && value >= 0 && value <= 1000;
    }

    static bool readDirection(std::istream& input, Vec3& value) {
        return readPosition(input, value) && std::hypot(value.x, value.y, value.z) >= 0.000001;
    }

    static bool validHexColor(const std::string& color) {
        if (color.size() == 7 && color.front() == '#' &&
            color.find_first_not_of("0123456789abcdefABCDEF", 1) == std::string::npos) {
            return true;
        }
        return color == "white" || color == "black" || color == "red" || color == "green" ||
            color == "blue" || color == "cyan" || color == "magenta" || color == "yellow";
    }

    static bool readColor(std::istream& input, std::string& color) {
        return (input >> color) && validHexColor(color);
    }

    static bool readLightSettings(std::istream& input, LightSettings& value) {
        unsigned enabled;
        float range;
        if (!readColor(input, value.color) || !(input >> enabled >> range) || enabled > 1 ||
            !(range == 0 || (range >= 0.001f && range <= 1000000))) return false;
        value.enabled = enabled != 0;
        if (range != 0) value.range = range;
        return true;
    }

    static bool readMeshSettings(std::istream& input, MeshSettings& value) {
        unsigned visible;
        if (!readColor(input, value.tint) || !(input >> visible) || visible > 1) return false;
        value.visible = visible != 0;
        return true;
    }

    static bool parseVec3Call(const std::string& expr, Vec3& out) {
        std::string trimmed = trim(expr);
        if (trimmed.compare(0, 4, "Vec3") != 0) return false;
        auto open = trimmed.find('(');
        auto close = trimmed.rfind(')');
        if (open == std::string::npos || close == std::string::npos || close <= open + 1) return false;
        if (trimmed.find_first_not_of(" \t\r", close + 1) != std::string::npos) return false;
        std::string inner = trimmed.substr(open + 1, close - open - 1);
        for (char& ch : inner) if (ch == ',') ch = ' ';
        std::istringstream ss(inner);
        ss.imbue(std::locale::classic());
        std::string extra;
        return readPosition(ss, out) && !(ss >> extra);
    }

    static bool parseQuotedString(const std::string& expr, std::string& out) {
        std::istringstream ss(trim(expr));
        std::string extra;
        return (ss >> std::quoted(out)) && !(ss >> extra);
    }

    static bool parseFloatValue(const std::string& expr, float& out) {
        std::istringstream ss(trim(expr));
        ss.imbue(std::locale::classic());
        std::string extra;
        return (ss >> out) && std::isfinite(out) && !(ss >> extra);
    }

    static bool parseBoolValue(const std::string& expr, bool& out) {
        const auto t = trim(expr);
        if (t == "true") { out = true; return true; }
        if (t == "false") { out = false; return true; }
        return false;
    }

    static bool parseSizeValue(const std::string& expr, size_t& out) {
        std::istringstream ss(trim(expr));
        ss.imbue(std::locale::classic());
        long long v = -1;
        std::string extra;
        if (!(ss >> v) || v < 0 || (ss >> extra)) return false;
        out = static_cast<size_t>(v);
        return true;
    }

    static std::string trim(const std::string& s) {
        const auto first = s.find_first_not_of(" \t\r\n");
        if (first == std::string::npos) return "";
        const auto last = s.find_last_not_of(" \t\r\n");
        return s.substr(first, last - first + 1);
    }

    void apply(World& world, Entity entity, const Values& values) const {
        if (!world.isAlive(entity)) return;
        if (values.name) world.addName(entity, *values.name);
        if (values.position && moveable(world, entity)) {
            world.getTransform3D(entity)->position = *values.position;
            if (auto* body = world.getRigidBody3D(entity)) body->position = *values.position;
        }
        if (values.intensity) {
            if (auto* value = light(world, entity)) *value = *values.intensity;
        }
        if (values.rotation && rotatable(world, entity)) world.getTransform3D(entity)->rotation = *values.rotation;
        if (values.direction) {
            if (auto* sun = world.getDirectionalLight3D(entity)) sun->direction = *values.direction;
        }
        if (const auto& settings = values.light) {
            if (auto* point = world.getPointLight3D(entity); point && settings->range) {
                point->color = settings->color;
                point->enabled = settings->enabled;
                point->range = *settings->range;
            } else if (auto* sun = world.getDirectionalLight3D(entity); sun && !settings->range) {
                sun->color = settings->color;
                sun->enabled = settings->enabled;
            }
        }
        if (values.mesh) {
            if (auto* mesh = world.getMeshRenderer3D(entity); hasMesh(mesh)) {
                mesh->tint = values.mesh->tint;
                mesh->visible = values.mesh->visible;
            }
        }
        if (values.meshAsset) {
            if (auto* renderer = world.getMeshRenderer3D(entity)) {
                std::filesystem::path full;
                if (resolveValidatedProjectAsset(*values.meshAsset, {".obj", ".zmodel"}, full)) {
                    auto& resources = resource::ResourceManager::getInstance();
                    const auto handle = resources.loadMeshHandle(full.u8string());
                    if (auto mesh = resources.loadMesh(handle); mesh && !mesh->geometry.vertices.empty()) {
                        renderer->meshHandle = handle;
                        renderer->mesh = std::move(mesh);
                        if (renderer->mesh->rig) renderer->animator.emplace(renderer->mesh->rig);
                        else renderer->animator.reset();
                    }
                }
            }
        }
        if (values.textureAsset) {
            if (auto* renderer = world.getMeshRenderer3D(entity)) {
                if (values.textureAsset->empty()) {
                    renderer->texturePath.clear();
                } else {
                    std::filesystem::path full;
                    if (resolveValidatedProjectAsset(*values.textureAsset, {".png", ".jpg", ".jpeg", ".bmp", ".tga"}, full)) {
                        renderer->texturePath = full.u8string();
                    }
                }
            }
        }
        if (values.materialAsset) {
            if (auto* renderer = world.getMeshRenderer3D(entity)) {
                if (values.materialAsset->empty()) {
                    renderer->materialHandle = {};
                    renderer->material.reset();
                } else {
                    std::filesystem::path full;
                    if (resolveValidatedProjectAsset(*values.materialAsset, {".zmat", ".mtl", ".mat", ".json"}, full)) {
                        auto& resources = resource::ResourceManager::getInstance();
                        const std::string& shaderPath = renderer->shaderHandle.path;
                        renderer->materialHandle = resources.loadMaterialHandle(full.u8string(), shaderPath);
                        renderer->material = resources.loadMaterial(renderer->materialHandle, shaderPath);
                    }
                }
            }
        }
        if (values.removeCollider) {
            world.removeBoxCollider3D(entity);
            world.removeSphereCollider3D(entity);
            world.removeCapsuleCollider3D(entity);
        }
        if (const auto& col = values.collider) {
            if (col->type == "box") {
                auto& box = world.addBoxCollider3D(entity);
                box.offset = col->offset;
                box.size = col->size;
                box.isTrigger = col->isTrigger;
                box.enabled = col->enabled;
            } else if (col->type == "sphere") {
                auto& sphere = world.addSphereCollider3D(entity);
                sphere.offset = col->offset;
                sphere.radius = std::max(0.01f, col->size.x);
                sphere.isTrigger = col->isTrigger;
                sphere.enabled = col->enabled;
            } else if (col->type == "capsule") {
                auto& capsule = world.addCapsuleCollider3D(entity);
                capsule.offset = col->offset;
                capsule.radius = std::max(0.01f, col->size.x);
                capsule.height = std::max(0.02f, col->size.y);
                capsule.isTrigger = col->isTrigger;
                capsule.enabled = col->enabled;
            }
        }
        if (const auto& cam = values.camera) {
            auto& camera = world.addCamera3D(entity);
            camera.fov = cam->fov;
            camera.nearClip = cam->nearClip;
            camera.farClip = cam->farClip;
            camera.primary = cam->primary;
            if (cam->primary) {
                for (const auto other : world.aliveEntities()) {
                    if (other == entity) continue;
                    if (auto* otherCam = world.getCamera3D(other)) otherCam->primary = false;
                }
            }
        }
        if (values.scale && scalable(world, entity)) {
            auto& scale = world.getTransform3D(entity)->scale;
            const auto& next = *values.scale;
            if (auto* box = world.getBoxCollider3D(entity)) {
                const Vec3 ratio{next.x / scale.x, next.y / scale.y, next.z / scale.z};
                box->size.x *= std::abs(ratio.x);
                box->size.y *= std::abs(ratio.y);
                box->size.z *= std::abs(ratio.z);
                box->offset.x *= ratio.x;
                box->offset.y *= ratio.y;
                box->offset.z *= ratio.z;
            }
            scale = next;
        }
    }

    bool readSavedV3(std::istream& file, Records& records) const {
        std::string line;
        bool inBlock = false;
        std::string sceneKey, stableId;
        Values values;
        auto finishBlock = [&]() -> bool {
            if (!key(sceneKey) || !key(stableId)) return false;
            if (values.created && !validCreation(*values.created)) return false;
            if (records.size() >= MaxRecords) return false;
            return records.emplace(std::make_pair(sceneKey, stableId), values).second;
        };
        while (std::getline(file, line)) {
            std::string t = trim(line);
            if (t.empty() || t.compare(0, 2, "//") == 0) continue;
            if (!inBlock) {
                if (t.compare(0, 5, "Void ") == 0 && t.back() == '{') {
                    inBlock = true;
                    sceneKey.clear();
                    stableId.clear();
                    values = Values{};
                    continue;
                }
                return false;
            }
            if (t == "}") {
                if (!finishBlock()) return false;
                inBlock = false;
                continue;
            }
            if (t.back() != ';') return false;
            t.pop_back();
            const auto eq = t.find('=');
            if (eq == std::string::npos) return false;
            const std::string lhs = trim(t.substr(0, eq));
            const std::string rhs = trim(t.substr(eq + 1));
            std::istringstream lhsStream(lhs);
            std::string type, field, extra;
            if (!(lhsStream >> type >> field) || (lhsStream >> extra)) return false;
            if (field == "scene" && type == "String") {
                if (!parseQuotedString(rhs, sceneKey)) return false;
            } else if (field == "id" && type == "String") {
                if (!parseQuotedString(rhs, stableId)) return false;
            } else if (field == "name" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !key(v)) return false;
                values.name = std::move(v);
            } else if (field == "sourceName" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !key(v)) return false;
                values.sourceName = std::move(v);
            } else if (field == "sourceOrder" && type == "Int") {
                size_t v = 0;
                if (!parseSizeValue(rhs, v)) return false;
                values.sourceOrder = v;
            } else if (field == "sourcePos" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v)) return false;
                values.sourcePos = v;
            } else if (field == "parentId" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (!v.empty() && !key(v))) return false;
                values.parent = std::move(v);
            } else if (field == "instanceSource" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !validReusableScenePath(v)) return false;
                values.instanceSource = std::move(v);
            } else if (field == "instanceNode" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !key(v)) return false;
                values.instanceNode = std::move(v);
            } else if (field == "instanceRoot" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !key(v)) return false;
                values.instanceRoot = std::move(v);
            } else if (field == "deleted" && type == "Bool") {
                bool v = false;
                if (!parseBoolValue(rhs, v)) return false;
                values.deleted = v;
            } else if (field == "createType" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (v != "empty" && v != "mesh" && v != "point" && v != "sun" && v != "camera")) return false;
                if (!values.created) values.created = CreatedEntity{};
                values.created->type = std::move(v);
            } else if (field == "createAsset" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (!v.empty() && !validAssetPath(v))) return false;
                if (!values.created) values.created = CreatedEntity{};
                values.created->asset = std::move(v);
            } else if (field == "position" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v)) return false;
                values.position = v;
            } else if (field == "rotation" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v)) return false;
                values.rotation = v;
            } else if (field == "scale" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v) || !validScale(v)) return false;
                values.scale = v;
            } else if (field == "direction" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v) || std::hypot(v.x, v.y, v.z) < 0.000001) return false;
                values.direction = v;
            } else if (field == "lightIntensity" && type == "Float") {
                float v = 0;
                if (!parseFloatValue(rhs, v) || v < 0 || v > 1000) return false;
                values.intensity = v;
            } else if (field == "lightColor" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !validHexColor(v)) return false;
                if (!values.light) values.light = LightSettings{};
                values.light->color = std::move(v);
            } else if (field == "lightEnabled" && type == "Bool") {
                bool v = true;
                if (!parseBoolValue(rhs, v)) return false;
                if (!values.light) values.light = LightSettings{};
                values.light->enabled = v;
            } else if (field == "lightRange" && type == "Float") {
                float v = 0;
                if (!parseFloatValue(rhs, v) || !(v >= 0.001f && v <= 1000000.0f)) return false;
                if (!values.light) values.light = LightSettings{};
                values.light->range = v;
            } else if (field == "meshTint" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !validHexColor(v)) return false;
                if (!values.mesh) values.mesh = MeshSettings{};
                values.mesh->tint = std::move(v);
            } else if (field == "meshVisible" && type == "Bool") {
                bool v = true;
                if (!parseBoolValue(rhs, v)) return false;
                if (!values.mesh) values.mesh = MeshSettings{};
                values.mesh->visible = v;
            } else if (field == "meshAsset" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !validAssetPath(v)) return false;
                values.meshAsset = std::move(v);
            } else if (field == "textureAsset" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (!v.empty() && !validAssetPath(v))) return false;
                values.textureAsset = std::move(v);
            } else if (field == "materialAsset" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (!v.empty() && !validAssetPath(v))) return false;
                values.materialAsset = std::move(v);
            } else if (field == "colliderType" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (v != "box" && v != "sphere" && v != "capsule")) return false;
                if (!values.collider) values.collider = ColliderSettings{};
                values.collider->type = std::move(v);
            } else if (field == "colliderOffset" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v)) return false;
                if (!values.collider) values.collider = ColliderSettings{};
                values.collider->offset = v;
            } else if (field == "colliderSize" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v) || !validScale(v)) return false;
                if (!values.collider) values.collider = ColliderSettings{};
                values.collider->size = v;
            } else if (field == "colliderTrigger" && type == "Bool") {
                bool v = false;
                if (!parseBoolValue(rhs, v)) return false;
                if (!values.collider) values.collider = ColliderSettings{};
                values.collider->isTrigger = v;
            } else if (field == "colliderEnabled" && type == "Bool") {
                bool v = true;
                if (!parseBoolValue(rhs, v)) return false;
                if (!values.collider) values.collider = ColliderSettings{};
                values.collider->enabled = v;
            } else if (field == "cameraFov" && type == "Float") {
                float v = 60.0f;
                if (!parseFloatValue(rhs, v) || !(v >= 10.0f && v <= 160.0f)) return false;
                if (!values.camera) values.camera = CameraSettings{};
                values.camera->fov = v;
            } else if (field == "cameraNear" && type == "Float") {
                float v = 0.1f;
                if (!parseFloatValue(rhs, v) || !(v >= 0.001f && v <= 1000.0f)) return false;
                if (!values.camera) values.camera = CameraSettings{};
                values.camera->nearClip = v;
            } else if (field == "cameraFar" && type == "Float") {
                float v = 1000.0f;
                if (!parseFloatValue(rhs, v) || !(v >= 1.0f && v <= 1000000.0f)) return false;
                if (!values.camera) values.camera = CameraSettings{};
                values.camera->farClip = v;
            } else if (field == "cameraPrimary" && type == "Bool") {
                bool v = false;
                if (!parseBoolValue(rhs, v)) return false;
                if (!values.camera) values.camera = CameraSettings{};
                values.camera->primary = v;
            } else {
                return false;
            }
        }
        return !inBlock && file.eof() && !file.bad();
    }

    bool readSaved(Records& records) const {
        std::error_code ec;
        auto filePath = saved;
        if (!std::filesystem::exists(filePath, ec) && !ec && filePath.extension() == L".zen")
            filePath.replace_extension(L".tsv");
        if (!std::filesystem::exists(filePath, ec)) return !ec;
        if (std::filesystem::file_size(filePath, ec) > 4 * 1024 * 1024 || ec) return false;
        std::ifstream file(filePath);
        std::string line;
        if (!std::getline(file, line)) return false;
        if (line == "// ZENITH_SCENE_EDITS_V3") return readSavedV3(file, records);

        const bool source = line == "// ZENITH_SCENE_EDITS_V2";
        if (!source && line != "ZENITH_SCENE_EDITS_V1" && line != "ZENITH_SCENE_EDITS_V2") return false;
        const bool current = source || line == "ZENITH_SCENE_EDITS_V2";
        if (source && (!std::getline(file, line) || line != "Void zenithStudioSceneEdits() {")) return false;
        struct LegacyEntry {
            std::string sceneKey, entityKey;
            size_t occurrence;
            Values values;
            std::optional<NamedEntity> parent;
        };
        std::vector<LegacyEntry> legacyEntries;
        std::map<std::tuple<std::string, std::string, size_t>, std::string> legacyIds;
        std::map<std::string, std::set<std::string>> legacyUsed;
        while (std::getline(file, line)) {
            if (source) {
                if (line == "}") {
                    while (std::getline(file, line)) if (line.find_first_not_of(" \t\r") != std::string::npos) return false;
                    break;
                }
                if (line.find_first_not_of(" \t\r") == std::string::npos) continue;
                if (line.compare(line.find_first_not_of(" \t\r"), 2, "//") == 0) continue;
                std::istringstream declaration(line);
                std::string type, identifier, payload, tail;
                char equals, semicolon;
                if (!(declaration >> type >> identifier >> equals >> std::quoted(payload) >> semicolon) ||
                    type != "String" || identifier.compare(0, 4, "edit") != 0 || equals != '=' || semicolon != ';' ||
                    (declaration >> tail)) return false;
                line = std::move(payload);
            }
            std::istringstream row(line);
            row.imbue(std::locale::classic());
            std::string sceneKey, entityKey, extra;
            unsigned fields;
            size_t occurrence = 0;
            Vec3 position, rotation, scale, direction;
            float intensity;
            LightSettings settings;
            MeshSettings mesh;
            NamedEntity parent;
            CreatedEntity created;
            if (!(row >> std::quoted(sceneKey) >> std::quoted(entityKey)) || (current && !(row >> occurrence)) ||
                !(row >> fields) || !key(sceneKey) || !key(entityKey) || fields < 1 || fields > (current ? 511u : 3u) ||
                ((fields & 1) && !readPosition(row, position)) ||
                ((fields & 2) && !readIntensity(row, intensity)) ||
                ((fields & 4) && !readPosition(row, rotation)) ||
                ((fields & 8) && (!readPosition(row, scale) || !validScale(scale))) ||
                ((fields & 16) && !readDirection(row, direction)) ||
                ((fields & 32) && !readLightSettings(row, settings)) ||
                ((fields & 64) && !readMeshSettings(row, mesh)) ||
                ((fields & 128) && (!(row >> std::quoted(parent.first) >> parent.second) ||
                   (parent.first.empty() ? parent.second != 0 : !key(parent.first)))) ||
                ((fields & 256) && (occurrence != 0 || !readCreation(row, created))) || (row >> extra) ||
                legacyEntries.size() >= MaxRecords) return false;
            Values values;
            values.name = entityKey;
            values.sourceName = entityKey;
            if (occurrence > 0) values.sourceOrder = occurrence;
            if (fields & 1) values.position = position;
            if (fields & 2) values.intensity = intensity;
            if (fields & 4) values.rotation = rotation;
            if (fields & 8) values.scale = scale;
            if (fields & 16) values.direction = direction;
            if (fields & 32) values.light = settings;
            if (fields & 64) values.mesh = mesh;
            if (fields & 256) values.created = created;
            const auto legacyKey = std::make_tuple(sceneKey, entityKey, occurrence);
            if (legacyIds.count(legacyKey)) return false;
            const auto sid = makeStableId(entityKey, occurrence, legacyUsed[sceneKey]);
            legacyIds.emplace(legacyKey, sid);
            legacyEntries.push_back({sceneKey, entityKey, occurrence, std::move(values),
                (fields & 128) ? std::optional<NamedEntity>{parent} : std::nullopt});
        }
        if (source && line != "}") return false;
        if (!source && (!file.eof() || file.bad())) return false;
        for (auto& entry : legacyEntries) {
            if (entry.parent) {
                if (entry.parent->first.empty()) entry.values.parent = std::string{};
                else {
                    const auto it = legacyIds.find(std::make_tuple(entry.sceneKey, entry.parent->first, entry.parent->second));
                    entry.values.parent = it != legacyIds.end() ? it->second : slugify(entry.parent->first, entry.parent->second);
                }
            }
            const auto sid = legacyIds.at(std::make_tuple(entry.sceneKey, entry.entityKey, entry.occurrence));
            records.emplace(std::make_pair(entry.sceneKey, sid), std::move(entry.values));
        }
        return true;
    }

    static bool hasOverrides(const Values& v) {
        return v.position || v.intensity || v.rotation || v.scale || v.direction || v.light || v.mesh || v.parent || v.deleted;
    }

    bool readPrefab(const std::string& relPath, std::vector<PrefabNode>& nodes) const {
        if (!validReusableScenePath(relPath)) return false;
        std::filesystem::path fullPath;
        try {
            const auto root = projectRootPath();
            fullPath = std::filesystem::canonical(root / std::filesystem::u8path(relPath));
            const auto relative = fullPath.lexically_relative(root);
            if (relative.empty() || relative.begin()->native() == L"..") return false;
        } catch (...) { return false; }
        std::error_code ec;
        if (!std::filesystem::exists(fullPath, ec) || std::filesystem::file_size(fullPath, ec) > 4 * 1024 * 1024 || ec) return false;
        std::ifstream file(fullPath);
        std::string line;
        if (!std::getline(file, line) || line != "// ZENITH_REUSABLE_SCENE_V1") return false;
        bool inBlock = false;
        PrefabNode current;
        while (std::getline(file, line)) {
            std::string t = trim(line);
            if (t.empty() || t.compare(0, 2, "//") == 0) continue;
            if (!inBlock) {
                if (t.compare(0, 5, "Void ") == 0 && t.back() == '{') {
                    inBlock = true;
                    current = PrefabNode{};
                    continue;
                }
                return false;
            }
            if (t == "}") {
                if (!key(current.nodeId)) return false;
                if (current.values.created && !validCreation(*current.values.created)) return false;
                nodes.push_back(std::move(current));
                inBlock = false;
                continue;
            }
            if (t.back() != ';') return false;
            t.pop_back();
            const auto eq = t.find('=');
            if (eq == std::string::npos) return false;
            const std::string lhs = trim(t.substr(0, eq));
            const std::string rhs = trim(t.substr(eq + 1));
            std::istringstream lhsStream(lhs);
            std::string type, field, extra;
            if (!(lhsStream >> type >> field) || (lhsStream >> extra)) return false;
            if (field == "nodeId" && type == "String") {
                if (!parseQuotedString(rhs, current.nodeId)) return false;
            } else if (field == "parentNode" && type == "String") {
                if (!parseQuotedString(rhs, current.parentNode)) return false;
            } else if (field == "name" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !key(v)) return false;
                current.values.name = std::move(v);
            } else if (field == "createType" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (v != "empty" && v != "mesh" && v != "point" && v != "sun")) return false;
                if (!current.values.created) current.values.created = CreatedEntity{};
                current.values.created->type = std::move(v);
            } else if (field == "createAsset" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || (!v.empty() && !validAssetPath(v))) return false;
                if (!current.values.created) current.values.created = CreatedEntity{};
                current.values.created->asset = std::move(v);
            } else if (field == "position" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v)) return false;
                current.values.position = v;
            } else if (field == "rotation" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v)) return false;
                current.values.rotation = v;
            } else if (field == "scale" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v) || !validScale(v)) return false;
                current.values.scale = v;
            } else if (field == "direction" && type == "Vec3") {
                Vec3 v;
                if (!parseVec3Call(rhs, v) || std::hypot(v.x, v.y, v.z) < 0.000001) return false;
                current.values.direction = v;
            } else if (field == "lightIntensity" && type == "Float") {
                float v = 0;
                if (!parseFloatValue(rhs, v) || v < 0 || v > 1000) return false;
                current.values.intensity = v;
            } else if (field == "lightColor" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !validHexColor(v)) return false;
                if (!current.values.light) current.values.light = LightSettings{};
                current.values.light->color = std::move(v);
            } else if (field == "lightEnabled" && type == "Bool") {
                bool v = true;
                if (!parseBoolValue(rhs, v)) return false;
                if (!current.values.light) current.values.light = LightSettings{};
                current.values.light->enabled = v;
            } else if (field == "lightRange" && type == "Float") {
                float v = 0;
                if (!parseFloatValue(rhs, v) || !(v >= 0.001f && v <= 1000000.0f)) return false;
                if (!current.values.light) current.values.light = LightSettings{};
                current.values.light->range = v;
            } else if (field == "meshTint" && type == "String") {
                std::string v;
                if (!parseQuotedString(rhs, v) || !validHexColor(v)) return false;
                if (!current.values.mesh) current.values.mesh = MeshSettings{};
                current.values.mesh->tint = std::move(v);
            } else if (field == "meshVisible" && type == "Bool") {
                bool v = true;
                if (!parseBoolValue(rhs, v)) return false;
                if (!current.values.mesh) current.values.mesh = MeshSettings{};
                current.values.mesh->visible = v;
            } else {
                return false;
            }
        }
        return !inBlock && !nodes.empty() && file.eof() && !file.bad();
    }

    bool writePrefab(const std::string& relPath, const std::vector<PrefabNode>& nodes) const {
        if (!validReusableScenePath(relPath) || nodes.empty()) return false;
        std::filesystem::path fullPath;
        try {
            const auto root = projectRootPath();
            const auto candidate = (root / std::filesystem::u8path(relPath)).lexically_normal();
            const auto relative = candidate.lexically_relative(root);
            if (relative.empty() || relative.begin()->native() == L"..") return false;
            std::filesystem::create_directories(candidate.parent_path());
            fullPath = candidate;
        } catch (...) { return false; }
        auto temporary = fullPath;
        temporary += L".tmp";
        std::ofstream out(temporary, std::ios::trunc);
        out.imbue(std::locale::classic());
        out << "// ZENITH_REUSABLE_SCENE_V1\n";
        size_t counter = 0;
        auto writeVec3 = [&](const char* field, const Vec3& v) {
            out << "    Vec3 " << field << " = Vec3(" << v.x << ", " << v.y << ", " << v.z << ");\n";
        };
        for (const auto& node : nodes) {
            out << std::setprecision(9);
            out << "Void prefabNode" << ++counter << "() {\n";
            out << "    String nodeId = " << std::quoted(node.nodeId) << ";\n";
            if (!node.parentNode.empty()) out << "    String parentNode = " << std::quoted(node.parentNode) << ";\n";
            if (node.values.name) out << "    String name = " << std::quoted(*node.values.name) << ";\n";
            if (node.values.created) {
                out << "    String createType = " << std::quoted(node.values.created->type) << ";\n";
                if (!node.values.created->asset.empty())
                    out << "    String createAsset = " << std::quoted(node.values.created->asset) << ";\n";
            }
            if (node.values.position) writeVec3("position", *node.values.position);
            if (node.values.rotation) writeVec3("rotation", *node.values.rotation);
            if (node.values.scale) writeVec3("scale", *node.values.scale);
            if (node.values.direction) writeVec3("direction", *node.values.direction);
            if (node.values.intensity) out << "    Float lightIntensity = " << *node.values.intensity << ";\n";
            if (node.values.light) {
                out << "    String lightColor = " << std::quoted(node.values.light->color) << ";\n";
                out << "    Bool lightEnabled = " << (node.values.light->enabled ? "true" : "false") << ";\n";
                if (node.values.light->range) out << "    Float lightRange = " << *node.values.light->range << ";\n";
            }
            if (node.values.mesh) {
                out << "    String meshTint = " << std::quoted(node.values.mesh->tint) << ";\n";
                out << "    Bool meshVisible = " << (node.values.mesh->visible ? "true" : "false") << ";\n";
            }
            out << "}\n";
        }
        out.close();
        if (out && MoveFileExW(temporary.c_str(), fullPath.c_str(), MOVEFILE_REPLACE_EXISTING)) return true;
        DeleteFileW(temporary.c_str());
        return false;
    }

    bool instantiatePrefab(World& world, const std::string& relPath, const std::string& rootStableId,
                           const std::string& rootName, const std::vector<PrefabNode>& nodes,
                           std::vector<std::pair<Entity, std::string>>& createdNodes) {
        std::map<std::string, Entity> nodeEntities;
        for (const auto& node : nodes) {
            const bool isRoot = node.parentNode.empty();
            const std::string sid = isRoot ? rootStableId : (rootStableId + "__" + node.nodeId);
            const std::string displayName = (isRoot && !rootName.empty())
                ? rootName
                : node.values.name.value_or(node.nodeId);
            const CreatedEntity ce = node.values.created.value_or(CreatedEntity{"empty", ""});
            const Entity entity = create(world, sid, displayName, ce);
            if (entity.index == 0) return false;
            apply(world, entity, node.values);
            if (isRoot && !rootName.empty()) world.addName(entity, rootName);
            world.setStableId(entity, sid);
            instanceMeta[sid] = {relPath, isRoot ? std::string{} : node.nodeId, rootStableId};
            nodeEntities[node.nodeId] = entity;
            if (!node.parentNode.empty()) {
                if (const auto pit = nodeEntities.find(node.parentNode); pit != nodeEntities.end()) {
                    attach(world, entity, pit->second);
                }
            }
            createdNodes.emplace_back(entity, isRoot ? std::string{} : node.nodeId);
        }
        return true;
    }

    bool save(World& world) {
        auto lockPath = saved;
        lockPath += L".lock";
        const HANDLE lock = CreateFileW(lockPath.c_str(), GENERIC_WRITE | DELETE, 0, nullptr, CREATE_NEW,
                                       FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, nullptr);
        if (lock == INVALID_HANDLE_VALUE) return false;
        struct Lock { HANDLE handle; ~Lock() { CloseHandle(handle); } } guard{lock};
        Records records;
        if (!readSaved(records)) return false;
        for (const auto& [stableId, draft] : drafts) {
            if (draft.after.deleted) {
                if (draft.after.created && !draft.after.instanceNode) {
                    records.erase({scene, stableId});
                } else {
                    auto& record = records[{scene, stableId}];
                    record.deleted = true;
                    if (!record.name && draft.before.name) record.name = draft.before.name;
                    if (draft.after.instanceSource) record.instanceSource = draft.after.instanceSource;
                    if (draft.after.instanceNode) record.instanceNode = draft.after.instanceNode;
                    if (draft.after.instanceRoot) record.instanceRoot = draft.after.instanceRoot;
                    if (const auto src = sourceOf.find(stableId); src != sourceOf.end()) {
                        if (record.name && *record.name != src->second.first) record.sourceName = src->second.first;
                        if (src->second.second > 0) record.sourceOrder = src->second.second;
                    }
                    if (!record.sourcePos) {
                        if (const auto sp = sourcePosOf.find(stableId); sp != sourcePosOf.end()) record.sourcePos = sp->second;
                    }
                }
                continue;
            }
            if (!world.isAlive(draft.entity)) return false;
            if (draft.after.parent && !draft.after.parent->empty() && !resolve(world, *draft.after.parent)) return false;
            if (draft.after.instanceNode && !draft.after.instanceNode->empty() && !hasOverrides(draft.after) && !draft.after.name) {
                continue;
            }
            auto& record = records[{scene, stableId}];
            record.deleted = false;
            if (draft.after.name) record.name = draft.after.name;
            else if (!record.name) {
                if (const auto* label = world.getName(draft.entity)) record.name = label->value;
            }
            if (const auto src = sourceOf.find(stableId); src != sourceOf.end()) {
                if (record.name && *record.name != src->second.first) record.sourceName = src->second.first;
                else record.sourceName.reset();
                if (src->second.second > 0) record.sourceOrder = src->second.second;
            }
            if (!record.sourcePos) {
                if (const auto sp = sourcePosOf.find(stableId); sp != sourcePosOf.end()) record.sourcePos = sp->second;
            }
            if (draft.after.position) record.position = draft.after.position;
            if (draft.after.intensity) record.intensity = draft.after.intensity;
            if (draft.after.rotation) record.rotation = draft.after.rotation;
            if (draft.after.scale) record.scale = draft.after.scale;
            if (draft.after.direction) record.direction = draft.after.direction;
            if (draft.after.light) record.light = draft.after.light;
            if (draft.after.mesh) record.mesh = draft.after.mesh;
            if (draft.after.meshAsset) record.meshAsset = draft.after.meshAsset;
            if (draft.after.textureAsset) record.textureAsset = draft.after.textureAsset;
            if (draft.after.materialAsset) record.materialAsset = draft.after.materialAsset;
            if (draft.after.collider) record.collider = draft.after.collider;
            if (draft.after.camera) record.camera = draft.after.camera;
            if (draft.after.parent) record.parent = draft.after.parent;
            if (draft.after.instanceSource) record.instanceSource = draft.after.instanceSource;
            if (draft.after.instanceNode) record.instanceNode = draft.after.instanceNode;
            if (draft.after.instanceRoot) record.instanceRoot = draft.after.instanceRoot;
            if (const auto im = instanceMeta.find(stableId); im != instanceMeta.end()) {
                const auto& [src, node, root] = im->second;
                if (!record.instanceSource) record.instanceSource = src;
                if (!node.empty()) {
                    if (!record.instanceNode) record.instanceNode = node;
                    if (!record.instanceRoot) record.instanceRoot = root;
                }
            }
            if (draft.after.created && !draft.after.instanceSource) record.created = draft.after.created;
        }
        if (records.size() > MaxRecords) return false;
        auto temporary = saved;
        temporary += L".tmp";
        std::ofstream out(temporary, std::ios::trunc);
        out.imbue(std::locale::classic());
        out << "// ZENITH_SCENE_EDITS_V3\n";
        size_t counter = 0;
        auto writeVec3 = [&](const char* field, const Vec3& v) {
            out << "    Vec3 " << field << " = Vec3(" << v.x << ", " << v.y << ", " << v.z << ");\n";
        };
        for (const auto& [keyPair, value] : records) {
            const auto& [sceneName, stableId] = keyPair;
            out << std::setprecision(9);
            out << "Void edit" << ++counter << "() {\n";
            out << "    String scene = " << std::quoted(sceneName) << ";\n";
            out << "    String id = " << std::quoted(stableId) << ";\n";
            if (value.name) out << "    String name = " << std::quoted(*value.name) << ";\n";
            if (value.sourceName && (!value.name || *value.sourceName != *value.name))
                out << "    String sourceName = " << std::quoted(*value.sourceName) << ";\n";
            if (value.sourceOrder && *value.sourceOrder > 0) {
                out << "    Int sourceOrder = " << *value.sourceOrder << ";\n";
                if (value.sourcePos) writeVec3("sourcePos", *value.sourcePos);
            }
            if (value.deleted) out << "    Bool deleted = true;\n";
            if (value.created) {
                out << "    String createType = " << std::quoted(value.created->type) << ";\n";
                if (!value.created->asset.empty())
                    out << "    String createAsset = " << std::quoted(value.created->asset) << ";\n";
            }
            if (value.parent) out << "    String parentId = " << std::quoted(*value.parent) << ";\n";
            if (value.instanceSource) out << "    String instanceSource = " << std::quoted(*value.instanceSource) << ";\n";
            if (value.instanceNode) out << "    String instanceNode = " << std::quoted(*value.instanceNode) << ";\n";
            if (value.instanceRoot) out << "    String instanceRoot = " << std::quoted(*value.instanceRoot) << ";\n";
            if (value.position) writeVec3("position", *value.position);
            if (value.rotation) writeVec3("rotation", *value.rotation);
            if (value.scale) writeVec3("scale", *value.scale);
            if (value.direction) writeVec3("direction", *value.direction);
            if (value.intensity) out << "    Float lightIntensity = " << *value.intensity << ";\n";
            if (value.light) {
                out << "    String lightColor = " << std::quoted(value.light->color) << ";\n";
                out << "    Bool lightEnabled = " << (value.light->enabled ? "true" : "false") << ";\n";
                if (value.light->range) out << "    Float lightRange = " << *value.light->range << ";\n";
            }
            if (value.mesh) {
                out << "    String meshTint = " << std::quoted(value.mesh->tint) << ";\n";
                out << "    Bool meshVisible = " << (value.mesh->visible ? "true" : "false") << ";\n";
            }
            if (value.meshAsset) out << "    String meshAsset = " << std::quoted(*value.meshAsset) << ";\n";
            if (value.textureAsset) out << "    String textureAsset = " << std::quoted(*value.textureAsset) << ";\n";
            if (value.materialAsset) out << "    String materialAsset = " << std::quoted(*value.materialAsset) << ";\n";
            if (value.collider) {
                out << "    String colliderType = " << std::quoted(value.collider->type) << ";\n";
                writeVec3("colliderOffset", value.collider->offset);
                writeVec3("colliderSize", value.collider->size);
                out << "    Bool colliderTrigger = " << (value.collider->isTrigger ? "true" : "false") << ";\n";
                out << "    Bool colliderEnabled = " << (value.collider->enabled ? "true" : "false") << ";\n";
            }
            if (value.camera) {
                out << "    Float cameraFov = " << value.camera->fov << ";\n";
                out << "    Float cameraNear = " << value.camera->nearClip << ";\n";
                out << "    Float cameraFar = " << value.camera->farClip << ";\n";
                out << "    Bool cameraPrimary = " << (value.camera->primary ? "true" : "false") << ";\n";
            }
            out << "}\n";
        }
        out.close();
        if (out && MoveFileExW(temporary.c_str(), saved.c_str(), MOVEFILE_REPLACE_EXISTING)) {
            graveyard = World{};
            return true;
        }
        DeleteFileW(temporary.c_str());
        return false;
    }

    void discard(World& world) {
        // Restore deleted onLoad() entities first.
        for (const auto& [stableId, draft] : drafts) {
            if (!draft.after.deleted || draft.after.created || !graveyard.isAlive(draft.deletedBackup)) continue;
            const auto entity = world.createEntity();
            world.copyEntityComponentsFrom(graveyard, draft.deletedBackup, entity, true);
            world.setStableId(entity, stableId);
            byId[stableId] = entity;
        }
        for (const auto& [stableId, draft] : drafts) {
            if (!draft.after.deleted || draft.after.created) continue;
            if (!draft.deletedParentId.empty()) {
                if (const auto entity = resolve(world, stableId); entity.index != 0) {
                    if (const auto parent = resolve(world, draft.deletedParentId); parent.index != 0)
                        attach(world, entity, parent);
                }
            }
        }
        for (const auto& [stableId, draft] : drafts) {
            if (draft.after.deleted || !world.isAlive(draft.entity) || draft.after.created) continue;
            apply(world, draft.entity, draft.before);
            if (draft.originalParent) attach(world, draft.entity, {});
        }
        for (const auto& [stableId, draft] : drafts) {
            if (!draft.after.deleted && !draft.after.created && draft.originalParent && world.isAlive(draft.entity))
                attach(world, draft.entity, *draft.originalParent);
        }
        for (const auto& [stableId, draft] : drafts) {
            if (!draft.after.created) continue;
            if (world.isAlive(draft.entity)) world.destroyEntity(draft.entity);
            byId.erase(stableId);
        }
        graveyard = World{};
    }

    Change beginChange(const std::string& key) const {
        Change change;
        change.key = key;
        if (const auto item = drafts.find(key); item != drafts.end()) change.previous = item->second;
        return change;
    }

    void remember(Change change) {
        if (change.branchOp == BranchOp::None) change.next = drafts.at(change.key);
        redo.clear();
        if (change.branchOp == BranchOp::None && change.drag && !undo.empty() &&
            undo.back().branchOp == BranchOp::None && undo.back().drag == change.drag && undo.back().key == change.key) {
            undo.back().after = std::move(change.after);
            undo.back().next = std::move(change.next);
            return;
        }
        if (undo.size() == 256) undo.erase(undo.begin());
        undo.push_back(std::move(change));
    }

    void restoreBranchNodes(World& world, const std::vector<BranchNode>& nodes, bool applyDraft) {
        std::vector<std::pair<Entity, std::string>> links;
        for (const auto& node : nodes) {
            if (!graveyard.isAlive(node.backup)) continue;
            const auto entity = world.createEntity();
            world.copyEntityComponentsFrom(graveyard, node.backup, entity, true);
            world.setStableId(entity, node.key);
            byId[node.key] = entity;
            if (node.source) sourceOf[node.key] = *node.source;
            if (applyDraft) {
                if (node.draft) {
                    auto rec = *node.draft;
                    rec.entity = entity;
                    drafts[node.key] = std::move(rec);
                } else {
                    drafts.erase(node.key);
                }
            }
            if (!node.parentKey.empty()) links.emplace_back(entity, node.parentKey);
        }
        for (const auto& [entity, parentKey] : links) {
            if (const auto parent = resolve(world, parentKey); parent.index != 0)
                attach(world, entity, parent);
        }
    }

    void removeBranchNodes(World& world, const std::vector<BranchNode>& nodes, bool markDeleted) {
        std::set<std::string> nodeKeys;
        for (const auto& node : nodes) nodeKeys.insert(node.key);
        std::vector<Entity> roots;
        for (const auto& node : nodes) {
            if (!nodeKeys.count(node.parentKey)) {
                if (const auto entity = resolve(world, node.key); entity.index != 0) roots.push_back(entity);
            }
            if (markDeleted) {
                if (node.draft && node.draft->after.created) {
                    drafts.erase(node.key);
                } else {
                    auto& d = drafts[node.key];
                    d.after.deleted = true;
                    d.deletedBackup = node.backup;
                    d.deletedParentId = node.parentKey;
                }
            } else {
                drafts.erase(node.key);
            }
            byId.erase(node.key);
        }
        for (const auto root : roots) {
            if (world.isAlive(root)) world.destroyEntityHierarchy(root);
        }
    }

    bool runHistory(World& world, bool backwards) {
        auto& from = backwards ? undo : redo;
        auto& to = backwards ? redo : undo;
        if (from.empty()) return false;
        auto& change = from.back();

        if (change.branchOp == BranchOp::Delete) {
            if (backwards) restoreBranchNodes(world, change.branch, true);
            else removeBranchNodes(world, change.branch, true);
            to.push_back(std::move(change));
            from.pop_back();
            return true;
        }
        if (change.branchOp == BranchOp::Duplicate) {
            if (backwards) removeBranchNodes(world, change.branch, false);
            else restoreBranchNodes(world, change.branch, true);
            to.push_back(std::move(change));
            from.pop_back();
            return true;
        }
        if (change.branchOp == BranchOp::Reparent) {
            for (const auto& entry : change.reparents) {
                const auto entity = resolve(world, entry.key);
                if (!entity) return false;
                const std::optional<std::string> targetKey = backwards ? entry.beforeParent : std::optional<std::string>{entry.afterParent};
                const auto parent = targetKey ? resolve(world, *targetKey) : entry.oldParent;
                if ((targetKey && !targetKey->empty() && !parent) || !attach(world, entity, parent)) return false;
                if (!backwards || entry.previous) {
                    auto record = backwards ? *entry.previous : entry.next;
                    record.entity = entity;
                    drafts[entry.key] = std::move(record);
                } else {
                    drafts.erase(entry.key);
                }
            }
            to.push_back(std::move(change));
            from.pop_back();
            return true;
        }

        auto entity = resolve(world, change.key);
        if (change.after.created && !backwards) {
            const std::string displayName = change.after.name ? *change.after.name : change.key;
            entity = create(world, change.key, displayName, *change.after.created);
            if (!entity) return false;
        } else if (!entity) return false;

        if (change.after.created && backwards) {
            if (!world.childrenOf(entity).empty()) return false;
            world.destroyEntity(entity);
            byId.erase(change.key);
        } else if (change.after.parent) {
            const auto& parentKey = backwards ? change.before.parent : change.after.parent;
            const auto parent = parentKey ? resolve(world, *parentKey) : change.oldParent;
            if ((parentKey && !parentKey->empty() && !parent) || !attach(world, entity, parent)) return false;
        } else if (!change.after.created) {
            apply(world, entity, backwards ? change.before : change.after);
            if (backwards && !change.prevPrimaryCameraId.empty()) {
                if (const auto prevEntity = resolve(world, change.prevPrimaryCameraId)) {
                    if (auto* prevCam = world.getCamera3D(prevEntity)) prevCam->primary = true;
                }
            }
        }

        if (!backwards || change.previous) {
            auto record = backwards ? *change.previous : change.next;
            record.entity = entity;
            drafts[change.key] = std::move(record);
        } else drafts.erase(change.key);
        to.push_back(std::move(change));
        from.pop_back();
        return true;
    }

    static std::vector<Entity> filterTopLevel(const World& world, const std::vector<Entity>& entities) {
        std::set<std::pair<uint32_t, uint32_t>> selectedSet;
        for (const auto e : entities) {
            if (world.isAlive(e)) selectedSet.insert({e.index, e.generation});
        }
        std::vector<Entity> roots;
        std::set<std::pair<uint32_t, uint32_t>> seen;
        for (const auto e : entities) {
            if (!world.isAlive(e) || !seen.insert({e.index, e.generation}).second) continue;
            bool hasSelectedAncestor = false;
            for (auto p = world.parentOf(e); p.index != 0; p = world.parentOf(p)) {
                if (selectedSet.count({p.index, p.generation})) {
                    hasSelectedAncestor = true;
                    break;
                }
            }
            if (!hasSelectedAncestor) roots.push_back(e);
        }
        return roots;
    }

    void collectBranchPreOrder(const World& world, Entity root, std::vector<Entity>& out) const {
        out.push_back(root);
        for (const auto child : world.childrenOf(root)) {
            collectBranchPreOrder(world, child, out);
        }
    }

    void editHierarchy(World& world, std::istream& input, const std::string& command) {
        std::string extra;
        if (command == "create") {
            std::string name;
            CreatedEntity value;
            if (!key(scene) || !(input >> std::quoted(name)) || !key(name) || !readCreation(input, value) || (input >> extra)) {
                message = "Enter a valid name and entity type.";
                return;
            }
            if (world.entityCount() >= 1024) { message = "The Scene Hierarchy is at its 1024-entity limit."; return; }
            const std::string stableId = makeStableId(name, 0, usedIds);
            const auto entity = create(world, stableId, name, value);
            if (entity.index == 0) { message = "Could not create entity. Use a valid name and project mesh."; return; }
            auto change = beginChange(stableId);
            auto& draft = drafts[change.key];
            draft.entity = entity;
            draft.after.name = change.after.name = name;
            draft.after.created = change.after.created = std::move(value);
            remember(std::move(change));
            message = "Entity created. Save it with Apply to Scene.";
            return;
        }
        if (command == "rename") {
            Entity entity;
            std::string newName;
            if (!(input >> entity.index >> entity.generation >> std::quoted(newName)) || !key(newName) || (input >> extra)) {
                message = "Enter a valid entity name.";
                return;
            }
            const auto sid = identity(world, entity);
            if (!sid) { message = "Live edit rejected. Refresh the selection and check the value."; return; }
            const auto* existing = world.getName(entity);
            const std::string oldName = existing ? existing->value : std::string{};
            if (oldName == newName) { message = "The entity already has this name."; return; }
            auto change = beginChange(*sid);
            auto& draft = drafts[change.key];
            draft.entity = entity;
            change.before.name = oldName;
            if (!draft.before.name) draft.before.name = oldName;
            draft.after.name = change.after.name = newName;
            world.addName(entity, newName);
            remember(std::move(change));
            message = "Entity renamed. Save it with Apply to Scene.";
            return;
        }
        if (command == "delete") {
            std::vector<Entity> targets;
            Entity e;
            while (input >> e.index >> e.generation) targets.push_back(e);
            if (targets.empty() || !input.eof()) { message = "Select one or more entities to delete."; return; }
            const auto roots = filterTopLevel(world, targets);
            if (roots.empty()) { message = "Select one or more entities to delete."; return; }
            std::vector<Entity> allNodes;
            for (const auto root : roots) collectBranchPreOrder(world, root, allNodes);
            for (const auto node : allNodes) {
                if (!identity(world, node)) { message = "Cannot delete unnamed or untracked entity."; return; }
            }
            Change change;
            change.branchOp = BranchOp::Delete;
            for (const auto node : allNodes) {
                const auto sid = *identity(world, node);
                const auto p = world.parentOf(node);
                const std::string parentSid = p.index != 0 ? identity(world, p).value_or(std::string{}) : std::string{};
                const Entity backup = graveyard.createEntity();
                graveyard.copyEntityComponentsFrom(world, node, backup, true);
                BranchNode bn;
                bn.key = sid;
                bn.parentKey = parentSid;
                bn.backup = backup;
                if (const auto src = sourceOf.find(sid); src != sourceOf.end()) bn.source = src->second;
                if (const auto d = drafts.find(sid); d != drafts.end()) bn.draft = d->second;
                change.branch.push_back(std::move(bn));
            }
            removeBranchNodes(world, change.branch, true);
            remember(std::move(change));
            message = allNodes.size() > 1 ? "Deleted branch. Undo restores it, or Apply to Scene to save."
                                          : "Entity deleted. Undo restores it, or Apply to Scene to save.";
            return;
        }
        if (command == "duplicate") {
            std::vector<Entity> targets;
            Entity e;
            while (input >> e.index >> e.generation) targets.push_back(e);
            if (targets.empty() || !input.eof()) { message = "Select one or more entities to duplicate."; return; }
            const auto roots = filterTopLevel(world, targets);
            if (roots.empty()) { message = "Select one or more entities to duplicate."; return; }
            std::vector<Entity> allSources;
            for (const auto root : roots) collectBranchPreOrder(world, root, allSources);
            if (world.entityCount() + allSources.size() > 1024) {
                message = "The Scene Hierarchy is at its 1024-entity limit.";
                return;
            }
            for (const auto src : allSources) {
                if (!identity(world, src)) { message = "Cannot duplicate untracked entity."; return; }
            }
            Change change;
            change.branchOp = BranchOp::Duplicate;
            std::map<std::pair<uint32_t, uint32_t>, std::pair<Entity, std::string>> clonedMap;
            for (size_t idx = 0; idx < allSources.size(); ++idx) {
                const Entity src = allSources[idx];
                const bool isRoot = std::find(roots.begin(), roots.end(), src) != roots.end();
                const auto* srcLabel = world.getName(src);
                const std::string baseName = srcLabel ? srcLabel->value : "Entity";
                const std::string cloneName = isRoot ? makeCopyName(world, baseName) : baseName;
                const std::string cloneId = makeStableId(cloneName, 0, usedIds);
                const Entity clone = world.createEntity();
                world.copyEntityComponentsFrom(world, src, clone, false);
                world.addName(clone, cloneName);
                world.setStableId(clone, cloneId);
                byId[cloneId] = clone;
                clonedMap[{src.index, src.generation}] = {clone, cloneId};

                std::string parentSid;
                const Entity srcParent = world.parentOf(src);
                if (srcParent.index != 0) {
                    const auto it = clonedMap.find({srcParent.index, srcParent.generation});
                    if (it != clonedMap.end()) {
                        attach(world, clone, it->second.first);
                        parentSid = it->second.second;
                    } else if (const auto psid = identity(world, srcParent)) {
                        attach(world, clone, srcParent);
                        parentSid = *psid;
                    }
                }

                CreatedEntity created{"empty", ""};
                const auto srcSid = *identity(world, src);
                if (const auto d = drafts.find(srcSid); d != drafts.end() && d->second.after.created) {
                    created = *d->second.after.created;
                } else if (const auto* mesh = world.getMeshRenderer3D(clone)) {
                    const std::string rel = resolveProjectMeshAsset(mesh);
                    if (!rel.empty()) created = {"mesh", rel};
                } else if (world.getPointLight3D(clone)) {
                    created = {"point", ""};
                } else if (world.getDirectionalLight3D(clone)) {
                    created = {"sun", ""};
                }

                auto& draft = drafts[cloneId];
                draft.entity = clone;
                draft.after.name = cloneName;
                draft.after.created = created;
                if (!parentSid.empty()) draft.after.parent = parentSid;
                if (const auto* t = world.getTransform3D(clone)) {
                    draft.after.position = t->position;
                    draft.after.rotation = t->rotation;
                    draft.after.scale = t->scale;
                }
                if (const auto l = lightSettings(world, clone)) draft.after.light = *l;
                if (const auto* val = light(world, clone)) draft.after.intensity = *val;
                if (const auto* sun = world.getDirectionalLight3D(clone)) draft.after.direction = sun->direction;
                if (const auto* mesh = world.getMeshRenderer3D(clone); hasMesh(mesh)) {
                    draft.after.mesh = MeshSettings{mesh->tint, mesh->visible};
                }

                const Entity backup = graveyard.createEntity();
                graveyard.copyEntityComponentsFrom(world, clone, backup, true);
                BranchNode bn;
                bn.key = cloneId;
                bn.parentKey = parentSid;
                bn.backup = backup;
                bn.draft = draft;
                change.branch.push_back(std::move(bn));
            }
            remember(std::move(change));
            message = allSources.size() > 1 ? "Duplicated branch. Save it with Apply to Scene."
                                            : "Entity duplicated. Save it with Apply to Scene.";
            return;
        }
        if (command == "reparent_many") {
            Entity parent;
            if (!(input >> parent.index >> parent.generation) || (parent.index == 0 && parent.generation != 0)) {
                message = "Invalid parent selection.";
                return;
            }
            std::vector<Entity> children;
            Entity child;
            while (input >> child.index >> child.generation) children.push_back(child);
            if (children.empty() || !input.eof()) { message = "Invalid entity selection."; return; }
            const auto roots = filterTopLevel(world, children);
            const auto parentKey = parent.index == 0 ? std::optional<std::string>{std::string{}} : identity(world, parent);
            if (!parentKey || (parent.index != 0 && !world.getTransform3D(parent))) {
                message = "Change Parent requires a named 3D target.";
                return;
            }
            for (const auto r : roots) {
                if (!identity(world, r) || !reparentableBranch(world, r)) {
                    message = "Change Parent requires a named 3D branch with no physics bodies or colliders.";
                    return;
                }
                bool createsCycle = (r == parent);
                for (auto p = parent; !createsCycle && p.index != 0; p = world.parentOf(p)) {
                    if (p == r) createsCycle = true;
                }
                if (createsCycle) {
                    message = "That parent would create a cycle.";
                    return;
                }
            }
            Change change;
            change.branchOp = BranchOp::Reparent;
            for (const auto r : roots) {
                const auto rKey = *identity(world, r);
                const auto previous = world.parentOf(r);
                if (previous == parent) continue;
                if (!attach(world, r, parent)) { message = "That parent would create a cycle."; return; }
                ReparentEntry entry;
                entry.key = rKey;
                if (const auto it = drafts.find(rKey); it != drafts.end()) entry.previous = it->second;
                entry.oldParent = previous;
                entry.beforeParent = previous ? identity(world, previous) : std::optional<std::string>{std::string{}};
                entry.afterParent = *parentKey;
                auto& draft = drafts[rKey];
                draft.entity = r;
                if (!draft.originalParent) draft.originalParent = previous;
                draft.after.parent = *parentKey;
                entry.next = draft;
                change.reparents.push_back(std::move(entry));
            }
            if (change.reparents.empty()) { message = "The selection already has this parent."; return; }
            remember(std::move(change));
            message = "Parent changed. Save it with Apply to Scene.";
            return;
        }
        if (command == "save_branch") {
            Entity rootEntity;
            std::string relPath;
            if (!(input >> rootEntity.index >> rootEntity.generation >> std::quoted(relPath)) || !validReusableScenePath(relPath) || (input >> extra)) {
                message = "Enter a valid .zscene.zen path.";
                return;
            }
            const auto rootSid = identity(world, rootEntity);
            if (!rootSid) { message = "Select a named entity branch to save."; return; }
            std::vector<Entity> branchEntities;
            collectBranchPreOrder(world, rootEntity, branchEntities);
            std::vector<PrefabNode> nodes;
            std::map<std::pair<uint32_t, uint32_t>, std::string> nodeIdMap;
            std::set<std::string> usedNodeIds;
            for (size_t idx = 0; idx < branchEntities.size(); ++idx) {
                const Entity e = branchEntities[idx];
                const bool isRoot = (idx == 0);
                const auto* label = world.getName(e);
                const std::string displayName = label ? label->value : "Entity";
                std::string nid;
                if (isRoot) {
                    nid = "root";
                    usedNodeIds.insert(nid);
                } else {
                    nid = makeStableId(displayName, 0, usedNodeIds);
                }
                nodeIdMap[{e.index, e.generation}] = nid;
                PrefabNode pn;
                pn.nodeId = nid;
                if (!isRoot) {
                    const Entity p = world.parentOf(e);
                    if (const auto pit = nodeIdMap.find({p.index, p.generation}); pit != nodeIdMap.end())
                        pn.parentNode = pit->second;
                }
                pn.values.name = displayName;
                CreatedEntity ce{"empty", ""};
                if (const auto sid = identity(world, e)) {
                    if (const auto d = drafts.find(*sid); d != drafts.end() && d->second.after.created) {
                        ce = *d->second.after.created;
                    } else if (const auto* mesh = world.getMeshRenderer3D(e)) {
                        const std::string rel = resolveProjectMeshAsset(mesh);
                        if (!rel.empty()) ce = {"mesh", rel};
                    } else if (world.getPointLight3D(e)) {
                        ce = {"point", ""};
                    } else if (world.getDirectionalLight3D(e)) {
                        ce = {"sun", ""};
                    }
                }
                pn.values.created = ce;
                if (const auto* t = world.getTransform3D(e)) {
                    pn.values.position = isRoot ? Vec3{0.0f, 0.0f, 0.0f} : t->position;
                    pn.values.rotation = t->rotation;
                    pn.values.scale = t->scale;
                }
                if (const auto l = lightSettings(world, e)) pn.values.light = *l;
                if (const auto* val = light(world, e)) pn.values.intensity = *val;
                if (const auto* sun = world.getDirectionalLight3D(e)) pn.values.direction = sun->direction;
                if (const auto* mesh = world.getMeshRenderer3D(e); hasMesh(mesh)) {
                    pn.values.mesh = MeshSettings{mesh->tint, mesh->visible};
                }
                nodes.push_back(std::move(pn));
            }
            if (!writePrefab(relPath, nodes)) {
                message = "Could not save reusable scene file.";
                return;
            }
            // Refresh live instances of this reusable scene in the current world without overwriting overrides.
            for (const auto& [sid, meta] : instanceMeta) {
                const auto& [instSrc, instNode, instRoot] = meta;
                if (instSrc != relPath) continue;
                const std::string targetNode = instNode.empty() ? "root" : instNode;
                const auto dIt = drafts.find(sid);
                const Values* ov = (dIt != drafts.end()) ? &dIt->second.after : nullptr;
                if (ov && ov->deleted) continue;
                for (const auto& pn : nodes) {
                    if (pn.nodeId != targetNode) continue;
                    const Entity inst = resolve(world, sid);
                    if (inst.index == 0) break;
                    Values inherited = pn.values;
                    if ((ov && ov->name) || targetNode == "root") inherited.name.reset();
                    if ((ov && ov->position) || targetNode == "root") inherited.position.reset();
                    if (ov && ov->rotation) inherited.rotation.reset();
                    if (ov && ov->scale) inherited.scale.reset();
                    if (ov && ov->direction) inherited.direction.reset();
                    if (ov && ov->intensity) inherited.intensity.reset();
                    if (ov && ov->light) inherited.light.reset();
                    if (ov && ov->mesh) inherited.mesh.reset();
                    apply(world, inst, inherited);
                    break;
                }
            }
            message = "Saved reusable scene.";
            return;
        }
        if (command == "place_scene") {
            std::string relPath, customName;
            if (!(input >> std::quoted(relPath)) || !validReusableScenePath(relPath)) {
                message = "Choose a valid .zscene.zen file.";
                return;
            }
            if (input >> std::quoted(customName)) {
                if (!key(customName) || (input >> extra)) {
                    message = "Enter a valid instance name.";
                    return;
                }
            } else if (!input.eof()) {
                message = "Enter a valid instance name.";
                return;
            }
            std::vector<PrefabNode> nodes;
            if (!readPrefab(relPath, nodes)) {
                message = "Could not read reusable scene file.";
                return;
            }
            if (world.entityCount() + nodes.size() > 1024) {
                message = "The Scene Hierarchy is at its 1024-entity limit.";
                return;
            }
            const std::string baseName = !customName.empty() ? customName : nodes.front().values.name.value_or("Scene");
            const std::string rootName = makeCopyName(world, baseName).find(" Copy") != std::string::npos && !customName.empty()
                ? customName
                : (std::any_of(byId.begin(), byId.end(), [&](const auto& p) {
                    const auto* l = world.getName(p.second);
                    return l && l->value == baseName;
                }) ? makeCopyName(world, baseName) : baseName);
            const std::string rootSid = makeStableId(rootName, 0, usedIds);
            std::vector<std::pair<Entity, std::string>> createdNodes;
            if (!instantiatePrefab(world, relPath, rootSid, rootName, nodes, createdNodes)) {
                for (const auto& [e, _] : createdNodes) {
                    if (const auto sid = identity(world, e)) byId.erase(*sid);
                    if (world.isAlive(e)) world.destroyEntity(e);
                }
                message = "Could not instantiate reusable scene.";
                return;
            }
            Change change;
            change.branchOp = BranchOp::Duplicate;
            for (const auto& [entity, nodeId] : createdNodes) {
                const auto sid = *identity(world, entity);
                const Entity p = world.parentOf(entity);
                const std::string parentSid = p.index != 0 ? identity(world, p).value_or(std::string{}) : std::string{};
                auto& draft = drafts[sid];
                draft.entity = entity;
                draft.after.created = CreatedEntity{"empty", ""};
                draft.after.instanceSource = relPath;
                if (nodeId.empty()) {
                    draft.after.name = rootName;
                } else {
                    draft.after.instanceNode = nodeId;
                    draft.after.instanceRoot = rootSid;
                }
                const Entity backup = graveyard.createEntity();
                graveyard.copyEntityComponentsFrom(world, entity, backup, true);
                BranchNode bn;
                bn.key = sid;
                bn.parentKey = parentSid;
                bn.backup = backup;
                bn.draft = draft;
                change.branch.push_back(std::move(bn));
            }
            remember(std::move(change));
            message = "Placed reusable scene. Save it with Apply to Scene.";
            return;
        }
        Entity child, parent;
        if (!(input >> child.index >> child.generation >> parent.index >> parent.generation) || (input >> extra) ||
            (parent.index == 0 && parent.generation != 0)) { message = "Invalid parent selection."; return; }
        const auto childKey = identity(world, child);
        const auto parentKey = parent.index == 0 ? std::optional<std::string>{std::string{}} : identity(world, parent);
        if (!childKey || !parentKey || (parent.index != 0 && !world.getTransform3D(parent)) || !reparentableBranch(world, child)) {
            message = "Change Parent requires a named 3D branch with no physics bodies or colliders.";
            return;
        }
        const auto previous = world.parentOf(child);
        if (previous == parent) { message = "The entity already has this parent."; return; }
        if (!attach(world, child, parent)) { message = "That parent would create a cycle."; return; }
        auto change = beginChange(*childKey);
        change.oldParent = previous;
        change.before.parent = previous ? identity(world, previous) : std::optional<std::string>{std::string{}};
        change.after.parent = *parentKey;
        auto& draft = drafts[*childKey];
        draft.entity = child;
        if (!draft.originalParent) draft.originalParent = previous;
        draft.after.parent = *parentKey;
        remember(std::move(change));
        message = "Parent changed. Save it with Apply to Scene.";
    }

public:
    void start(World& world, const std::string& name) {
        scene = name;
        byId.clear();
        sourceOf.clear();
        sourcePosOf.clear();
        instanceMeta.clear();
        usedIds.clear();
        drafts.clear();
        undo.clear();
        redo.clear();
        graveyard = World{};
        message.clear();
        acknowledged = 0;
        if (const auto* file = _wgetenv(L"ZENITH_STUDIO_SCENE"); file && *file)
            request = std::filesystem::path(file).parent_path() / "scene-request.tsv";
        if (const auto* file = _wgetenv(L"ZENITH_SCENE_EDITS"); file && *file) saved = file;
        else saved = "zenith.scene-edits.zen";
        std::error_code ec;
        auto legacy = saved;
        legacy.replace_extension(L".tsv");
        const bool hasSavedFile = std::filesystem::exists(saved, ec) || std::filesystem::exists(legacy, ec);
        if (!key(scene) || (request.empty() && !hasSavedFile)) return;

        Records records;
        if (hasSavedFile && !readSaved(records)) {
            message = "Could not read the saved scene edits.";
            std::cerr << "[Scene edits] " << message << '\n';
            return;
        }
        for (const auto& [keyPair, values] : records) {
            if (keyPair.first == scene && (values.created || values.instanceSource)) usedIds.insert(keyPair.second);
        }

        std::map<std::string, std::vector<Entity>> startup;
        for (const auto entity : world.aliveEntities()) {
            if (const auto* sid = world.getStableId(entity); sid && key(sid->value) && !byId.count(sid->value)) {
                usedIds.insert(sid->value);
                byId.emplace(sid->value, entity);
                continue;
            }
            const auto* label = world.getName(entity);
            if (!label || !key(label->value)) continue;
            startup[label->value].push_back(entity);
        }

        auto sameVec3 = [](const Vec3& a, const Vec3& b) {
            return std::abs(a.x - b.x) < 1e-3f && std::abs(a.y - b.y) < 1e-3f && std::abs(a.z - b.z) < 1e-3f;
        };
        for (const auto& [entityName, matches] : startup) {
            std::vector<std::string> assigned(matches.size());
            if (matches.size() > 1) {
                for (size_t i = 0; i < matches.size(); ++i) {
                    const auto* tr = world.getTransform3D(matches[i]);
                    if (!tr) continue;
                    for (const auto& [keyPair, values] : records) {
                        if (keyPair.first != scene || values.created || byId.count(keyPair.second) || !values.sourcePos) continue;
                        const std::string& src = values.sourceName ? *values.sourceName : values.name.value_or(std::string{});
                        if (src == entityName && sameVec3(tr->position, *values.sourcePos)) {
                            assigned[i] = keyPair.second;
                            usedIds.insert(assigned[i]);
                            byId.emplace(assigned[i], matches[i]);
                            break;
                        }
                    }
                }
            }
            for (size_t i = 0; i < matches.size(); ++i) {
                const Entity entity = matches[i];
                const size_t occurrence = matches.size() == 1 ? 0 : i + 1;
                std::string matchedId = assigned[i];
                if (matchedId.empty()) {
                    for (const auto& [keyPair, values] : records) {
                        if (keyPair.first != scene || values.created || byId.count(keyPair.second)) continue;
                        const std::string& src = values.sourceName ? *values.sourceName : values.name.value_or(std::string{});
                        const size_t srcOcc = values.sourceOrder.value_or(0);
                        if (src == entityName && srcOcc == occurrence) {
                            matchedId = keyPair.second;
                            break;
                        }
                    }
                }
                const std::string stableId = !matchedId.empty()
                    ? (usedIds.insert(matchedId), matchedId)
                    : (matches.size() > 1 ? makeSignatureStableId(world, entity, entityName, usedIds)
                                          : makeStableId(entityName, occurrence, usedIds));
                world.setStableId(entity, stableId);
                byId.emplace(stableId, entity);
                sourceOf.emplace(stableId, NamedEntity{entityName, occurrence});
                if (const auto* tr = world.getTransform3D(entity)) {
                    sourcePosOf[stableId] = tr->position;
                }
            }
        }

        std::set<std::string> unavailable;
        for (const auto& [keyPair, values] : records) {
            const auto& [sceneName, stableId] = keyPair;
            if (sceneName != scene || values.deleted || !values.created || values.instanceSource) continue;
            const std::string displayName = values.name ? *values.name : stableId;
            if (create(world, stableId, displayName, *values.created).index == 0) {
                unavailable.insert(stableId);
                message = "Some saved entities could not be created. Check their names and assets.";
            }
        }
        for (const auto& [keyPair, values] : records) {
            const auto& [sceneName, stableId] = keyPair;
            if (sceneName != scene || values.deleted || !values.instanceSource || values.instanceNode) continue;
            std::vector<PrefabNode> nodes;
            std::vector<std::pair<Entity, std::string>> createdNodes;
            const std::string displayName = values.name ? *values.name : stableId;
            if (!readPrefab(*values.instanceSource, nodes) ||
                !instantiatePrefab(world, *values.instanceSource, stableId, displayName, nodes, createdNodes)) {
                unavailable.insert(stableId);
                message = "Some reusable scenes could not be loaded.";
            }
        }
        for (const auto& [keyPair, values] : records) {
            const auto& [sceneName, stableId] = keyPair;
            if (sceneName != scene || !values.deleted) continue;
            if (const auto entity = resolve(world, stableId); entity.index != 0) {
                world.destroyEntityHierarchy(entity);
                byId.erase(stableId);
            }
        }
        struct ParentLink { Entity child, parent, previous; };
        std::vector<ParentLink> links;
        for (const auto& [keyPair, values] : records) {
            const auto& [sceneName, stableId] = keyPair;
            if (sceneName != scene || values.deleted || unavailable.count(stableId)) continue;
            const auto entity = resolve(world, stableId);
            if (entity.index == 0) continue;
            apply(world, entity, values);
            if (values.parent) {
                const auto parent = unavailable.count(*values.parent) ? Entity{} : resolve(world, *values.parent);
                if ((values.parent->empty() || world.getTransform3D(parent)) && reparentableBranch(world, entity))
                    links.push_back({entity, parent, world.parentOf(entity)});
                else message = "Some saved parents could not be restored.";
            }
        }
        for (const auto& link : links) attach(world, link.child, {});
        for (const auto& link : links) {
            if (!attach(world, link.child, link.parent)) {
                attach(world, link.child, link.previous);
                message = "Some saved parents could not be restored.";
            }
        }
    }

    static std::optional<ColliderSettings> colliderSettings(const World& world, Entity entity) {
        if (const auto* box = world.getBoxCollider3D(entity))
            return ColliderSettings{"box", box->offset, box->size, box->isTrigger, box->enabled};
        if (const auto* sphere = world.getSphereCollider3D(entity))
            return ColliderSettings{"sphere", sphere->offset, {sphere->radius, sphere->radius, sphere->radius}, sphere->isTrigger, sphere->enabled};
        if (const auto* capsule = world.getCapsuleCollider3D(entity))
            return ColliderSettings{"capsule", capsule->offset, {capsule->radius, capsule->height, capsule->radius}, capsule->isTrigger, capsule->enabled};
        return std::nullopt;
    }

    static std::optional<CameraSettings> cameraSettings(const World& world, Entity entity) {
        if (const auto* cam = world.getCamera3D(entity))
            return CameraSettings{cam->fov, cam->nearClip, cam->farClip, cam->primary};
        return std::nullopt;
    }

    unsigned editable(World& world, Entity entity) const {
        if (request.empty() || !identity(world, entity)) return 0;
        const bool hasCollider = world.getBoxCollider3D(entity) || world.getSphereCollider3D(entity) || world.getCapsuleCollider3D(entity);
        return (moveable(world, entity) ? 1 : 0) + (light(world, entity) ? 34 : 0) +
            (rotatable(world, entity) ? 4 : 0) + (scalable(world, entity) ? 8 : 0) +
            (world.getDirectionalLight3D(entity) ? 16 : 0) + (hasMesh(world.getMeshRenderer3D(entity)) ? 64 : 0) +
            (reparentable(world, entity) ? 128 : 0) + (world.getTransform3D(entity) ? 256 : 0) + 512 +
            (world.getCamera3D(entity) ? 1024 : 0) + (hasCollider ? 2048 : 0);
    }

    void poll(World& world) {
        if (request.empty()) return;
        std::ifstream file(request, std::ios::binary);
        if (!file) return;
        std::vector<char> bytes(16385, 0);
        file.read(bytes.data(), static_cast<std::streamsize>(bytes.size()));
        const auto length = file.gcount();
        file.close();
        DeleteFileW(request.c_str());
        if (length >= static_cast<std::streamsize>(bytes.size())) return;
        std::istringstream input(std::string(bytes.data(), static_cast<size_t>(length)));
        input.imbue(std::locale::classic());
        uint64_t sequence;
        std::string command, extra;
        if (!(input >> sequence >> command) || sequence <= acknowledged) return;
        acknowledged = sequence;
        if ((command == "save" || command == "discard") && !(input >> extra)) {
            if (drafts.empty()) message = "No live edits to apply.";
            else if (command == "save" && !save(world)) message = "Could not save scene edits. Check the project file and try again.";
            else {
                if (command == "discard") discard(world);
                drafts.clear();
                undo.clear();
                redo.clear();
                message = command == "save" ? "Saved scene edits." : "Reverted live edits.";
            }
            return;
        }
        if ((command == "undo" || command == "redo") && !(input >> extra)) {
            const bool backwards = command == "undo";
            message = runHistory(world, backwards) ? (backwards ? "Undid scene edit." : "Redid scene edit.") : "No available scene edit for this action.";
            return;
        }
        if (command == "create" || command == "reparent" || command == "reparent_many" ||
            command == "rename" || command == "delete" || command == "duplicate" ||
            command == "save_branch" || command == "place_scene") {
            editHierarchy(world, input, command);
            return;
        }
        Entity entity;
        Values values;
        Vec3 vector;
        float intensity;
        LightSettings settings;
        MeshSettings mesh;
        uint64_t drag = 0;
        if (command == "collider") {
            Entity entity;
            ColliderSettings col;
            unsigned trig = 0, en = 1;
            uint64_t drag = 0;
            if (!(input >> entity.index >> entity.generation >> col.type) ||
                (col.type != "box" && col.type != "sphere" && col.type != "capsule") ||
                !readPosition(input, col.offset) || !readPosition(input, col.size) || !validScale(col.size) ||
                !(input >> trig >> en) || trig > 1 || en > 1 ||
                !(editable(world, entity) & 256) ||
                !(!(input >> extra) || (extra == "drag" && (input >> drag) && drag != 0 && !(input >> extra)))) {
                message = "Live edit rejected. Check the collider values.";
                return;
            }
            col.isTrigger = trig != 0;
            col.enabled = en != 0;
            const auto sid = identity(world, entity);
            if (!sid) return;
            auto change = beginChange(*sid);
            change.drag = drag;
            auto& draft = drafts[change.key];
            draft.entity = entity;
            change.before.collider = colliderSettings(world, entity);
            if (!change.before.collider) change.before.removeCollider = true;
            if (!draft.before.collider && !draft.before.removeCollider) {
                draft.before.collider = change.before.collider;
                draft.before.removeCollider = change.before.removeCollider;
            }
            draft.after.collider = values.collider = col;
            apply(world, entity, values);
            change.after = std::move(values);
            remember(std::move(change));
            message = "Collider updated. Save it with Apply to Scene.";
            return;
        }
        if (command == "camera") {
            Entity entity;
            CameraSettings cam;
            unsigned prim = 0;
            if (!(input >> entity.index >> entity.generation >> cam.fov >> cam.nearClip >> cam.farClip >> prim) ||
                (input >> extra) || !(editable(world, entity) & 1024) ||
                !(cam.fov >= 10.0f && cam.fov <= 160.0f) ||
                !(cam.nearClip >= 0.001f && cam.nearClip <= 1000.0f) ||
                !(cam.farClip >= 1.0f && cam.farClip <= 1000000.0f) || prim > 1) {
                message = "Live edit rejected. Check the camera values.";
                return;
            }
            cam.primary = prim != 0;
            const auto sid = identity(world, entity);
            if (!sid) return;
            auto change = beginChange(*sid);
            auto& draft = drafts[change.key];
            draft.entity = entity;
            change.before.camera = cameraSettings(world, entity);
            if (!draft.before.camera) draft.before.camera = change.before.camera;
            if (cam.primary) {
                for (const auto other : world.aliveEntities()) {
                    if (other == entity) continue;
                    if (const auto* otherCam = world.getCamera3D(other); otherCam && otherCam->primary) {
                        if (const auto otherId = identity(world, other)) {
                            change.prevPrimaryCameraId = *otherId;
                            break;
                        }
                    }
                }
            }
            draft.after.camera = values.camera = cam;
            apply(world, entity, values);
            change.after = std::move(values);
            remember(std::move(change));
            message = "Camera updated. Save it with Apply to Scene.";
            return;
        }
        if (command == "mesh_asset" || command == "texture_asset" || command == "material_asset") {
            Entity entity;
            std::string relPath;
            if (!(input >> entity.index >> entity.generation >> std::quoted(relPath)) || (input >> extra) ||
                !(editable(world, entity) & 64)) {
                message = "Live edit rejected. Refresh the selection and check the asset path.";
                return;
            }
            std::filesystem::path full;
            const bool valid = command == "mesh_asset"
                ? resolveValidatedProjectAsset(relPath, {".obj", ".zmodel"}, full)
                : command == "texture_asset"
                ? (relPath.empty() || resolveValidatedProjectAsset(relPath, {".png", ".jpg", ".jpeg", ".bmp", ".tga"}, full))
                : (relPath.empty() || resolveValidatedProjectAsset(relPath, {".zmat", ".mtl", ".mat", ".json"}, full));
            if (!valid) {
                message = "Choose a valid project asset.";
                return;
            }
            const auto sid = identity(world, entity);
            if (!sid) return;
            auto change = beginChange(*sid);
            auto& draft = drafts[change.key];
            draft.entity = entity;
            const auto* renderer = world.getMeshRenderer3D(entity);
            if (command == "mesh_asset") {
                const std::string prev = resolveProjectMeshAsset(renderer);
                change.before.meshAsset = prev;
                if (!draft.before.meshAsset) draft.before.meshAsset = prev;
                draft.after.meshAsset = values.meshAsset = relPath;
            } else if (command == "texture_asset") {
                const std::string prev = toProjectRelativeAsset(renderer->texturePath, {".png", ".jpg", ".jpeg", ".bmp", ".tga"});
                change.before.textureAsset = prev;
                if (!draft.before.textureAsset) draft.before.textureAsset = prev;
                draft.after.textureAsset = values.textureAsset = relPath;
            } else {
                const std::string prev = toProjectRelativeAsset(renderer->materialHandle.path, {".zmat", ".mtl", ".mat", ".json"});
                change.before.materialAsset = prev;
                if (!draft.before.materialAsset) draft.before.materialAsset = prev;
                draft.after.materialAsset = values.materialAsset = relPath;
            }
            apply(world, entity, values);
            change.after = std::move(values);
            remember(std::move(change));
            message = "Live edit applied. Save it with Apply to Scene.";
            return;
        }
        const unsigned mask = command == "position" ? 1 : command == "intensity" ? 2 :
            command == "rotation" ? 4 : command == "scale" ? 8 : command == "direction" ? 16 :
            command == "light" ? 32 : command == "mesh" ? 64 : 0;
        const bool valid = (input >> entity.index >> entity.generation) && (editable(world, entity) & mask) &&
            (mask == 2 ? readIntensity(input, intensity) : mask == 16 ? readDirection(input, vector) :
             mask == 32 ? readLightSettings(input, settings) && (settings.range.has_value() == (world.getPointLight3D(entity) != nullptr)) :
             mask == 64 ? readMeshSettings(input, mesh) :
             readPosition(input, vector)) &&
            (mask != 8 || validScale(vector)) && (!(input >> extra) ||
                (extra == "drag" && (mask & 29) && (input >> drag) && drag != 0 && !(input >> extra)));
        if (!valid) { message = "Live edit rejected. Refresh the selection and check the value."; return; }
        auto change = beginChange(*identity(world, entity));
        change.drag = drag;
        auto& draft = drafts[change.key];
        draft.entity = entity;
        if (mask == 1) {
            change.before.position = world.getTransform3D(entity)->position;
            if (!draft.before.position) draft.before.position = change.before.position;
            draft.after.position = values.position = vector;
        } else if (mask == 2) {
            change.before.intensity = *light(world, entity);
            if (!draft.before.intensity) draft.before.intensity = change.before.intensity;
            draft.after.intensity = values.intensity = intensity;
        } else if (mask == 4) {
            change.before.rotation = world.getTransform3D(entity)->rotation;
            if (!draft.before.rotation) draft.before.rotation = change.before.rotation;
            draft.after.rotation = values.rotation = vector;
        } else if (mask == 8) {
            change.before.scale = world.getTransform3D(entity)->scale;
            if (!draft.before.scale) draft.before.scale = change.before.scale;
            draft.after.scale = values.scale = vector;
        } else if (mask == 16) {
            change.before.direction = world.getDirectionalLight3D(entity)->direction;
            if (!draft.before.direction) draft.before.direction = change.before.direction;
            draft.after.direction = values.direction = vector;
        } else if (mask == 32) {
            change.before.light = lightSettings(world, entity);
            if (!draft.before.light) draft.before.light = change.before.light;
            draft.after.light = values.light = settings;
        } else {
            const auto* renderer = world.getMeshRenderer3D(entity);
            change.before.mesh = MeshSettings{renderer->tint, renderer->visible};
            if (!draft.before.mesh) draft.before.mesh = change.before.mesh;
            draft.after.mesh = values.mesh = mesh;
        }
        apply(world, entity, values);
        change.after = std::move(values);
        remember(std::move(change));
        message = "Live edit applied. Save it with Apply to Scene.";
    }

    size_t pendingCount() const { return drafts.size(); }
    size_t undoCount() const { return undo.size(); }
    size_t redoCount() const { return redo.size(); }
    uint64_t reply() const { return acknowledged; }
    const std::string& status() const { return message; }
};

} // namespace zenith
#endif
#endif
