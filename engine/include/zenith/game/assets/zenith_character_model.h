#ifndef ZENITH_CHARACTER_MODEL_H
#define ZENITH_CHARACTER_MODEL_H

#include "../zenith_animation3d.h"
#include "../zenith_texture.h"

#include <cctype>
#include <iomanip>
#include <unordered_map>
#include <unordered_set>

namespace zenith::character_model {

inline bool isPackage(const std::filesystem::path& path) {
    auto extension = path.extension().string();
    std::transform(extension.begin(), extension.end(), extension.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    return extension == ".zmodel";
}

inline std::shared_ptr<const animation3d::Rig> load(const std::string& path, std::string& error) {
    namespace fs = std::filesystem;
    size_t lineNumber = 1;
    try {
        const auto package = fs::canonical(fs::u8path(path));
        const auto folder = package.parent_path();
        const auto dependency = [&](const std::string& name, const char* extension) {
            const auto relative = fs::u8path(name);
            if (relative.empty() || relative.has_root_path() || relative != relative.filename() ||
                relative.extension() != extension || name.find('\0') != std::string::npos) {
                throw std::runtime_error("expected a sibling " + std::string(extension) + " file, got " + name);
            }
            const auto requested = folder / relative;
            std::error_code ec;
            auto resolved = fs::canonical(requested, ec);
            if (ec || resolved.parent_path() != folder || !fs::is_regular_file(resolved, ec))
                throw std::runtime_error("missing or inaccessible dependency " + requested.u8string());
            return resolved.u8string();
        };

        std::istringstream manifest(readFileBounded(package.u8string(), 256 * 1024, TaskControl{}));
        std::string line, meshPath, rigPath;
        if (!std::getline(manifest, line) || (line != "zenith-model 1" && line != "zenith-model 1\r"))
            throw std::runtime_error("expected zenith-model 1");
        std::unordered_map<std::string, MeshData::Part> materials;
        while (std::getline(manifest, line)) {
            ++lineNumber;
            std::istringstream record(line);
            std::string kind;
            if (!(record >> kind)) continue;
            if (kind == "mesh" || kind == "rig") {
                std::string name;
                auto& target = kind == "mesh" ? meshPath : rigPath;
                if (!target.empty() || !(record >> std::quoted(name)))
                    throw std::runtime_error("invalid or duplicate " + kind + " record");
                target = dependency(name, kind == "mesh" ? ".obj" : ".zanim");
            } else if (kind == "material") {
                MeshData::Part info;
                std::string texture;
                if (!(record >> info.name >> std::quoted(info.materialName) >>
                      info.color[0] >> info.color[1] >> info.color[2] >> std::quoted(texture)) ||
                    info.materialName.empty() || materials.size() >= 256 ||
                    !std::all_of(info.color.begin(), info.color.end(), [](float c) { return c >= 0 && c <= 1; }))
                    throw std::runtime_error("invalid material record");
                if (!texture.empty()) info.texturePath = dependency(texture, ".bmp");
                const auto partName = info.name;
                if (!materials.emplace(partName, std::move(info)).second)
                    throw std::runtime_error("duplicate material part");
            } else throw std::runtime_error("unknown model record " + kind);
            std::string extra;
            if (record >> extra) throw std::runtime_error("unexpected extra model field");
        }
        lineNumber = 0;
        if (meshPath.empty() || rigPath.empty()) throw std::runtime_error("mesh and rig records are required");
        MeshData geometry;
        if (!loadObjMesh(meshPath, geometry, error)) throw std::runtime_error(error);
        std::unordered_set<std::string> usedParts, checkedTextures;
        for (auto& part : geometry.parts) {
            const auto material = materials.find(part.name);
            if (material == materials.end()) throw std::runtime_error("missing material for mesh part " + part.name);
            usedParts.insert(part.name);
            part.materialName = material->second.materialName;
            part.color = material->second.color;
            part.texturePath = material->second.texturePath;
            if (!part.texturePath.empty()) {
                if (!geometry.hasTexcoords) throw std::runtime_error("textured model is missing UVs: " + meshPath);
                if (checkedTextures.insert(part.texturePath).second &&
                    !TextureManager::decodeBMPFile(part.texturePath, error).width) throw std::runtime_error(error);
            }
        }
        if (usedParts.size() != materials.size()) throw std::runtime_error("material names a part absent from " + meshPath);
        std::istringstream animation(readFileBounded(rigPath, 32 * 1024 * 1024, TaskControl{}));
        auto rig = animation3d::load(animation, geometry, error);
        if (!rig) throw std::runtime_error(rigPath + ":" + error);
        return rig;
    } catch (const std::exception& failure) {
        error = path + (lineNumber ? ":" + std::to_string(lineNumber) : "") + ": " + failure.what();
        return {};
    }
}

inline void report(std::ostream& output, const std::string& path, const animation3d::Rig& rig) {
    output << "Model: " << path << '\n' << rig.bindMesh.vertices.size() / 3 << " triangles, "
           << rig.bones.size() << " bones, " << rig.clips.size() << " clips\n";
    for (const auto& part : rig.bindMesh.parts) {
        if (part.materialName.empty()) continue;
        output << "Material: " << part.materialName;
        if (!part.texturePath.empty()) output << " | Texture: " << part.texturePath;
        output << '\n';
    }
    for (const auto& clip : rig.clips)
        output << "Clip: " << clip.name << " (" << clip.duration << " s)\n";
    output << std::flush;
}

} // namespace zenith::character_model

#endif
