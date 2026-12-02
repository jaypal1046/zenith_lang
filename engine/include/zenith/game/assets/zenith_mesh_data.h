#ifndef ZENITH_MESH_DATA_H
#define ZENITH_MESH_DATA_H

#include "../zenith_async_tasks.h"

#include <array>
#include <algorithm>
#include <charconv>
#include <cmath>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>
#include <utility>
#include <functional>

namespace zenith {
struct MeshVertex {
    float x, y, z, u, v, nx, ny, nz;
};
struct MeshData {
    struct Part {
        std::string name;
        size_t first = 0, count = 0;
        std::string materialName, texturePath;
        std::array<float, 3> color{1, 1, 1};
    };
    std::vector<MeshVertex> vertices;
    std::vector<Part> parts;
    bool hasTexcoords = true;
};

// shortcut: static OBJ triangles/quads with one externally bound texture; use glTF for materials and skinning.
inline bool parseObjMesh(std::istream& file,const std::string& path,MeshData& output,std::string& error,
                         const std::function<void()>& checkStopped={}) {
    error.clear();
    if(checkStopped) checkStopped();
    std::vector<std::array<float, 3>> positions, normals;
    std::vector<std::array<float, 2>> texcoords;
    MeshData mesh;
    std::string line;
    size_t lineNumber = 0;
    std::string partName;
    auto fail = [&](const std::string& message) {error = path + ":" + std::to_string(lineNumber) + ": " + message; return false;};
    auto index = [](const std::string& value, size_t count, int& resolved) {
        int raw = 0;
        auto parsed = std::from_chars(value.data(), value.data() + value.size(), raw);
        if (parsed.ec != std::errc{} || parsed.ptr != value.data()+value.size() || raw == 0) return false;
        const long long actual = raw > 0 ? static_cast<long long>(raw)-1 : static_cast<long long>(count)+raw;
        if (actual < 0 || actual >= static_cast<long long>(count)) return false;
        resolved = static_cast<int>(actual); return true;
    };
    while (std::getline(file, line)) {
        if(checkStopped) checkStopped();
        ++lineNumber;
        if (line.size() > 4096) return fail("Line exceeds 4096 bytes");
        line.erase(line.find('#') == std::string::npos ? line.size() : line.find('#'));
        std::istringstream input(line);
        std::string kind; input >> kind;
        if (kind.empty()) continue;
        if (kind == "v" || kind == "vn" || kind == "vt") {
            std::array<float, 3> value{};
            const int count = kind == "vt" ? 2 : 3;
            for (int i=0; i<count; ++i)
                if (!(input >> value[i]) || !std::isfinite(value[i]) || std::fabs(value[i]) > 1000000)
                    return fail("Invalid or out-of-range coordinate");
            std::string extra;
            if (input >> extra) return fail("Extra vertex fields unsupported; export XYZ positions and UV coordinates");
            if (positions.size()+normals.size()+texcoords.size() >= 1000000) return fail("Too many attributes");
            if (kind == "v") positions.push_back(value);
            else if (kind == "vt") texcoords.push_back({value[0], value[1]});
            else {
                float length = std::hypot(value[0], value[1], value[2]);
                if (length < 0.000001f) return fail("Zero-length normal");
                for (float& v : value) v /= length;
                normals.push_back(value);
            }
        } else if (kind == "f") {
            std::vector<MeshVertex> face;
            std::vector<bool> hasNormal;
            std::string token;
            while (input >> token) {
                if (face.size() == 4) return fail("Only triangles/quads supported; triangulate polygons before export");
                const auto slash = token.find('/');
                const auto second = slash == std::string::npos ? slash : token.find('/', slash+1);
                int p=0,t=0,n=0;
                if (!index(token.substr(0,slash), positions.size(), p)) return fail("Invalid position index");
                std::string uv = slash == std::string::npos ? "" : token.substr(slash+1, second == std::string::npos ? second : second-slash-1);
                std::string normal = second == std::string::npos ? "" : token.substr(second+1);
                if ((slash != std::string::npos && second == std::string::npos && uv.empty()) ||
                    (second != std::string::npos && normal.empty())) return fail("Incomplete face index");
                if ((!uv.empty() && !index(uv, texcoords.size(), t)) || (!normal.empty() && !index(normal, normals.size(), n)))
                    return fail("Invalid UV or normal index");
                const auto& pos = positions[p];
                MeshVertex vertex{pos[0],pos[1],pos[2],0,0,0,0,0};
                if (!uv.empty()) {vertex.u=texcoords[t][0];vertex.v=texcoords[t][1];}
                else mesh.hasTexcoords=false;
                if (!normal.empty()) {vertex.nx=normals[n][0];vertex.ny=normals[n][1];vertex.nz=normals[n][2];}
                face.push_back(vertex);hasNormal.push_back(!normal.empty());
            }
            if (face.size() < 3) return fail("Face needs at least three vertices");
            if (face.size() == 4) {
                float reference[3]{};
                for (size_t i=0;i<4;++i) {
                    const auto& a=face[i];const auto& b=face[(i+1)%4];const auto& c=face[(i+2)%4];
                    float ux=b.x-a.x,uy=b.y-a.y,uz=b.z-a.z,vx=c.x-b.x,vy=c.y-b.y,vz=c.z-b.z;
                    float normal[]={uy*vz-uz*vy,uz*vx-ux*vz,ux*vy-uy*vx};
                    float length=std::hypot(normal[0],normal[1],normal[2]);
                    if (length<0.000001f) return fail("Degenerate quad");
                    for (float& component:normal) component/=length;
                    if (i==0) std::copy(normal,normal+3,reference);
                    else if (normal[0]*reference[0]+normal[1]*reference[1]+normal[2]*reference[2]<0.999f)
                        return fail("Quad must be planar and convex; export triangles");
                }
            }
            if (mesh.parts.empty() || mesh.parts.back().name != partName)
                mesh.parts.push_back({partName,mesh.vertices.size(),0});
            for (size_t i=1;i+1<face.size();++i) {
                auto a=face[0],b=face[i],c=face[i+1];
                const float ux=b.x-a.x,uy=b.y-a.y,uz=b.z-a.z,vx=c.x-a.x,vy=c.y-a.y,vz=c.z-a.z;
                float nx=uy*vz-uz*vy,ny=uz*vx-ux*vz,nz=ux*vy-uy*vx;
                float length=std::hypot(nx,ny,nz);
                if (length < 0.000001f || !std::isfinite(length)) return fail("Degenerate triangle");
                std::array<MeshVertex,3> triangle{{a,b,c}};
                const bool supplied[] = {hasNormal[0],hasNormal[i],hasNormal[i+1]};
                for (size_t j=0;j<3;++j) {
                    if (!supplied[j]) {triangle[j].nx=nx/length;triangle[j].ny=ny/length;triangle[j].nz=nz/length;}
                    mesh.vertices.push_back(triangle[j]);
                }
                mesh.parts.back().count += 3;
                if (mesh.vertices.size() > 1000000) return fail("Expanded mesh exceeds one million vertices");
            }
        } else if (kind == "o" || kind == "g") {
            if (!(input >> partName)) partName.clear();
        } else if (kind != "s" && kind != "mtllib" && kind != "usemtl") {
            return fail("Unsupported OBJ record: " + kind);
        }
    }
    if (file.bad()) return fail("Read failed");
    if (mesh.vertices.empty()) return fail("OBJ contains no triangles");
    if(checkStopped) checkStopped();
    output = std::move(mesh);
    return true;
}

inline bool loadObjMesh(const std::string& path,MeshData& output,std::string& error) {
    error.clear();
    try {
        auto bytes=readFileBounded(path,32*1024*1024,TaskControl{});
        std::istringstream file(bytes);
        return parseObjMesh(file,path,output,error);
    } catch(const std::exception& e) {error=e.what();return false;}
}
} // namespace zenith
#endif
