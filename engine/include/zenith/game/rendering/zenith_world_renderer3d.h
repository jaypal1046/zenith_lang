#ifndef ZENITH_WORLD_RENDERER3D_H
#define ZENITH_WORLD_RENDERER3D_H

#include "../zenith_world.h"
#include "../zenith_camera3d.h"
#include "../zenith_texture.h"
#include <charconv>
#include <limits>
#include <stdexcept>

namespace zenith {
class WorldRenderer3D {
    std::unordered_map<std::string,Texture2D> textures_;
    size_t textureBytes_=0,textureBudget_=0;
#ifdef _WIN32
    HGLRC context_=nullptr;

    static std::vector<game::Transform3D> transforms(const game::World& world,game::EntityId entity) {
        std::vector<game::Transform3D> chain;
        size_t visited=0;
        while(world.isAlive(entity)) {
            if(++visited>world.entityCount()) throw std::runtime_error("Cycle in 3D transform hierarchy");
            if(const auto* transform=world.getTransform3D(entity)) chain.push_back(*transform);
            entity=world.parentOf(entity);
        }
        std::reverse(chain.begin(),chain.end());
        return chain;
    }
    static void apply(const std::vector<game::Transform3D>& chain) {
        for(const auto& transform:chain) {
            glTranslatef(transform.position.x,transform.position.y,transform.position.z);
            constexpr float degrees=180.0f/3.14159265f;
            glRotatef(transform.rotation.z*degrees,0,0,1);glRotatef(transform.rotation.y*degrees,0,1,0);glRotatef(transform.rotation.x*degrees,1,0,0);
            glScalef(transform.scale.x,transform.scale.y,transform.scale.z);
        }
    }

public:
    static Color parseColor(const std::string& color) {
        if (color.size() == 7 && color.front() == '#') {
            unsigned int rgb = 0;
            const char* end = color.data() + color.size();
            const auto parsed = std::from_chars(color.data() + 1, end, rgb, 16);
            if (parsed.ec == std::errc{} && parsed.ptr == end) {
                return {((rgb >> 16) & 255) / 255.0f, ((rgb >> 8) & 255) / 255.0f, (rgb & 255) / 255.0f, 1.0f};
            }
        }
        if (color == "red") return Color::Red();
        if (color == "green") return Color::Green();
        if (color == "blue") return Color::Blue();
        if (color == "cyan") return Color::Cyan();
        if (color == "magenta") return Color::Magenta();
        if (color == "yellow") return Color::Yellow();
        if (color == "black") return Color::Black();
        return Color::White();
    }

private:
    static void setLight(GLenum slot, const GLfloat* position, const std::string& color,
                         float intensity, float attenuation) {
        const Color rgb = parseColor(color);
        const GLfloat diffuse[] = {rgb.r * intensity, rgb.g * intensity, rgb.b * intensity, 1.0f};
        const GLfloat none[] = {0.0f, 0.0f, 0.0f, 1.0f};
        glLightfv(slot, GL_POSITION, position);
        glLightfv(slot, GL_DIFFUSE, diffuse);
        glLightfv(slot, GL_AMBIENT, none);
        glLightfv(slot, GL_SPECULAR, none);
        glLightf(slot, GL_SPOT_CUTOFF, 180.0f);
        glLightf(slot, GL_CONSTANT_ATTENUATION, 1.0f);
        glLightf(slot, GL_LINEAR_ATTENUATION, 0.0f);
        glLightf(slot, GL_QUADRATIC_ATTENUATION, attenuation);
        glEnable(slot);
    }

    static void configureLighting(const game::World& world) {
        GLint maxLights = 0;
        glGetIntegerv(GL_MAX_LIGHTS, &maxLights);
        for (int i = 0; i < maxLights; ++i) glDisable(GL_LIGHT0 + i);

        int used = 0;
        for (auto entity : world.directionalLightEntities3D()) {
            if (used == maxLights) break;
            const auto& light = *world.getDirectionalLight3D(entity);
            const auto& direction = light.direction;
            const double length = std::hypot(static_cast<double>(direction.x), direction.y, direction.z);
            if (!light.enabled || !std::isfinite(light.intensity) || light.intensity <= 0.0f ||
                !std::isfinite(length) || length == 0.0) continue;

            // Scene direction describes where light travels. OpenGL expects the direction toward the source.
            const GLfloat position[] = {static_cast<float>(-direction.x / length),
                                        static_cast<float>(-direction.y / length),
                                        static_cast<float>(-direction.z / length), 0.0f};
            setLight(GL_LIGHT0 + used++, position, light.color, light.intensity, 0.0f);
        }
        for (auto entity : world.pointLightEntities3D()) {
            if (used == maxLights) break;
            const auto& light = *world.getPointLight3D(entity);
            if (!light.enabled || !std::isfinite(light.intensity) || light.intensity <= 0.0f ||
                !std::isfinite(light.range) || light.range <= 0.0f) continue;

            const auto chain = transforms(world, entity);
            const GLfloat origin[] = {0.0f, 0.0f, 0.0f, 1.0f};
            // Inverse quadratic falloff reaches 10% at the authored range.
            const float attenuation = static_cast<float>(std::min(9.0 / light.range / light.range,
                static_cast<double>(std::numeric_limits<GLfloat>::max())));
            glPushMatrix();
            apply(chain);
            setLight(GL_LIGHT0 + used++, origin, light.color, light.intensity, attenuation);
            glPopMatrix();
        }
        if (used == 0) return;

        const GLfloat ambient[] = {0.30f, 0.30f, 0.30f, 1.0f};
        const GLfloat none[] = {0.0f, 0.0f, 0.0f, 1.0f};
        glLightModelfv(GL_LIGHT_MODEL_AMBIENT, ambient);
        glLightModeli(GL_LIGHT_MODEL_TWO_SIDE, GL_FALSE);
        glMaterialfv(GL_FRONT_AND_BACK, GL_EMISSION, none);
        glMaterialfv(GL_FRONT_AND_BACK, GL_SPECULAR, none);
        glColorMaterial(GL_FRONT_AND_BACK, GL_AMBIENT_AND_DIFFUSE);
        glShadeModel(GL_SMOOTH);
        glEnable(GL_COLOR_MATERIAL);
        glEnable(GL_NORMALIZE);
        glEnable(GL_LIGHTING);
    }
#endif
public:
    WorldRenderer3D()=default;
    WorldRenderer3D(const WorldRenderer3D&)=delete;
    WorldRenderer3D& operator=(const WorldRenderer3D&)=delete;
    ~WorldRenderer3D() {clear();}
    size_t textureCount() const {return textures_.size();}
    size_t textureMemoryUsage() const {return textureBytes_;}
    size_t textureMemoryBudget() const {return textureBudget_;}
    bool setTextureMemoryBudget(size_t bytes) {
        if(bytes && bytes<textureBytes_) return false;
        textureBudget_=bytes;return true;
    }
    bool hasTexture(const std::string& path) const {return textures_.find(resource::normalizeAssetPath(path))!=textures_.end();}

    unsigned int cacheTexture(const std::string& path,const DecodedBMP& image) {
#ifdef _WIN32
        const auto current=wglGetCurrentContext();
        if(!current) throw std::runtime_error("3D texture upload requires a current OpenGL context");
        if(context_ && context_!=current) throw std::runtime_error("Clear 3D renderer resources before changing OpenGL contexts");
        context_=current;
        const auto key=resource::normalizeAssetPath(path);
        auto found=textures_.find(key);
        if(found!=textures_.end()) return found->second.id;
        const size_t bytes=image.pixels.size();
        if(textureBudget_ && bytes>textureBudget_-textureBytes_)
            throw std::runtime_error("3D texture memory budget exceeded: "+key);
        std::string error;
        auto texture=TextureManager::uploadBMP(image,key,error);
        if(!texture.id) throw std::runtime_error(error);
        try {textures_.emplace(key,texture);} catch(...) {glDeleteTextures(1,&texture.id);throw;}
        textureBytes_+=bytes;
        return texture.id;
#else
        throw std::runtime_error("3D texture upload requires Windows OpenGL");
#endif
    }

    void clear() {
#ifdef _WIN32
        if(context_ && wglGetCurrentContext()==context_)
            for(auto& entry:textures_) glDeleteTextures(1,&entry.second.id);
        context_=nullptr;
#endif
        textures_.clear();
        textureBytes_=0;
    }

    int draw(const game::World& world) {
#ifdef _WIN32
        HGLRC current=wglGetCurrentContext();
        if(!current) throw std::runtime_error("3D scene rendering requires a current OpenGL context");
        if(context_ && context_!=current) throw std::runtime_error("Clear 3D renderer resources before changing OpenGL contexts");
        context_=current;
        auto cameraEntity=world.primaryCamera3D();
        if(!cameraEntity) throw std::runtime_error("autoRenderWorld3D requires a primary Camera3D entity");
        const auto& settings=*world.getCamera3D(*cameraEntity);
        if(!std::isfinite(settings.fov) || settings.fov<=0 || settings.fov>=179 ||
           !std::isfinite(settings.nearClip) || !std::isfinite(settings.farClip) || settings.nearClip<=0 || settings.farClip<=settings.nearClip)
            throw std::runtime_error("Invalid 3D camera field of view or clip distances");
        if(!std::isfinite(settings.viewportOrigin.x) || !std::isfinite(settings.viewportOrigin.y) ||
           !std::isfinite(settings.viewportSize.x) || !std::isfinite(settings.viewportSize.y) || settings.viewportSize.x<=0 || settings.viewportSize.y<=0)
            throw std::runtime_error("Invalid 3D camera viewport");
        GLint viewport[4];glGetIntegerv(GL_VIEWPORT,viewport);
        float x=std::clamp(settings.viewportOrigin.x,0.0f,1.0f),y=std::clamp(settings.viewportOrigin.y,0.0f,1.0f);
        int width=static_cast<int>(viewport[2]*std::min(settings.viewportSize.x,1-x));
        int height=static_cast<int>(viewport[3]*std::min(settings.viewportSize.y,1-y));
        if(width<=0 || height<=0) return 0;
        const auto pose = world.cameraPose3D(*cameraEntity);
        if (!pose) throw std::runtime_error("Invalid 3D camera transform");
        Camera3D camera;
        camera.position = {pose->position.x, pose->position.y, pose->position.z};
        camera.target = {pose->position.x + pose->forward.x, pose->position.y + pose->forward.y, pose->position.z + pose->forward.z};
        camera.up = {pose->up.x, pose->up.y, pose->up.z};
        camera.fovy=settings.fov;camera.aspectRatio=static_cast<float>(width)/height;
        camera.nearClip=settings.nearClip;camera.farClip=settings.farClip;
        glPushAttrib(GL_ALL_ATTRIB_BITS);
        int left=viewport[0]+static_cast<int>(viewport[2]*x),bottom=viewport[1]+viewport[3]-static_cast<int>(viewport[3]*y)-height;
        glViewport(left,bottom,width,height);glEnable(GL_SCISSOR_TEST);glScissor(left,bottom,width,height);
        glDepthMask(GL_TRUE);glClear(GL_DEPTH_BUFFER_BIT);glDisable(GL_LIGHTING);
        Camera3D::beginCamera3D(camera);
        int drawn=0;
        const auto textureFor = [&](const std::string& path) -> GLuint {
            if (path.empty()) return 0;
            const auto normalized = resource::normalizeAssetPath(path);
            auto found = textures_.find(normalized);
            if (found == textures_.end()) {
                std::string error;
                auto image = TextureManager::decodeBMPFile(normalized, error);
                if (!image.width) throw std::runtime_error(error);
                cacheTexture(normalized, image);
                found = textures_.find(normalized);
            }
            return found->second.id;
        };
        struct MaterialOverride {
            Color tint = Color::White();
            std::string texturePath;
        };
        auto resolveMaterial = [&](const std::string& matPath) -> MaterialOverride {
            MaterialOverride out;
            if (matPath.empty()) return out;
            const auto normMat = resource::normalizeAssetPath(matPath);
            std::ifstream file(std::filesystem::u8path(normMat));
            if (!file) return out;
            const auto baseDir = std::filesystem::u8path(normMat).parent_path();
            std::string line;
            while (std::getline(file, line)) {
                auto trim = [](std::string s) {
                    size_t a = s.find_first_not_of(" \t\r\n");
                    if (a == std::string::npos) return std::string{};
                    size_t b = s.find_last_not_of(" \t\r\n");
                    return s.substr(a, b - a + 1);
                };
                std::string t = trim(line);
                if (t.empty() || t[0] == '#' || t.rfind("//", 0) == 0) continue;
                std::istringstream ss(t);
                std::string key;
                if (!(ss >> key)) continue;
                for (char& c : key) if (c == ':' || c == '=') c = ' ';
                std::istringstream ks(key);
                std::string k;
                ks >> k;
                if (k == "Kd" || k == "color" || k == "tint") {
                    std::string tok;
                    if (ss >> tok) {
                        if (!tok.empty() && tok[0] == '"' && tok.back() == '"' && tok.size() >= 2)
                            tok = tok.substr(1, tok.size() - 2);
                        if (!tok.empty() && (tok[0] == '#' || std::isalpha(static_cast<unsigned char>(tok[0])))) {
                            out.tint = parseColor(tok);
                        } else {
                            try {
                                float r = std::stof(tok), g = 1.0f, b = 1.0f;
                                if (ss >> g >> b) out.tint = Color{r, g, b, 1.0f};
                            } catch (...) {}
                        }
                    }
                } else if (k == "map_Kd" || k == "texture" || k == "albedo") {
                    std::string tex;
                    std::getline(ss, tex);
                    tex = trim(tex);
                    if (!tex.empty() && tex[0] == '"' && tex.back() == '"' && tex.size() >= 2)
                        tex = tex.substr(1, tex.size() - 2);
                    if (!tex.empty()) {
                        std::filesystem::path tp = std::filesystem::u8path(tex);
                        if (tp.is_relative() && !baseDir.empty() && std::filesystem::exists(baseDir / tp)) {
                            tp = baseDir / tp;
                        }
                        out.texturePath = tp.generic_string();
                    }
                }
            }
            return out;
        };
        try {
            configureLighting(world);
            glTexEnvi(GL_TEXTURE_ENV, GL_TEXTURE_ENV_MODE, GL_MODULATE);
            for(auto entity:world.meshEntities3D()) {
                const auto* mesh=world.getMeshRenderer3D(entity);
                if(!mesh || !mesh->visible) continue;
                if(!mesh->mesh || mesh->mesh->geometry.vertices.empty())
                    throw std::runtime_error("Visible 3D mesh has no imported geometry; use a valid OBJ or .zmodel: "+(mesh->mesh ? mesh->mesh->path : mesh->meshHandle.path));
                const auto& geometry = mesh->animator ? mesh->animator->geometry() : mesh->mesh->geometry;
                const MaterialOverride mat = resolveMaterial(mesh->materialHandle.path);
                const std::string effectiveTexPath = !mesh->texturePath.empty() ? mesh->texturePath : mat.texturePath;
                if (!effectiveTexPath.empty() && !geometry.hasTexcoords)
                    throw std::runtime_error("Textured mesh is missing UV coordinates: " + mesh->mesh->path);
                const auto overrideTexture = textureFor(effectiveTexPath);
                const auto chain=transforms(world,entity);
                glPushMatrix();
                apply(chain);
                const Color rawTint = parseColor(mesh->tint);
                const Color tint{rawTint.r * mat.tint.r, rawTint.g * mat.tint.g, rawTint.b * mat.tint.b, rawTint.a * mat.tint.a};
                try {
                    if (mesh->mesh->rig) {
                        for (const auto& part : geometry.parts) {
                            const Color color{part.color[0] * tint.r, part.color[1] * tint.g, part.color[2] * tint.b, tint.a};
                            Renderer3D::drawMesh(geometry, overrideTexture ? overrideTexture : textureFor(part.texturePath),
                                                 part.first, part.count, color);
                        }
                    } else Renderer3D::drawMesh(geometry, overrideTexture, 0, 0, tint);
                } catch (...) { glPopMatrix(); throw; }
                glPopMatrix();
                ++drawn;
            }
        } catch(...) {Camera3D::endCamera3D();glPopAttrib();throw;}
        Camera3D::endCamera3D();glPopAttrib();
        return drawn;
#else
        throw std::runtime_error("Native 3D scene rendering currently requires Windows OpenGL");
#endif
    }
};
} // namespace zenith
#endif
