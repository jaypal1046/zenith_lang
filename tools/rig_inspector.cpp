#include "zenith/game/zenith_game.h"
#include "zenith/game/zenith_rig_inspector.h"
#include <iostream>

#ifdef _WIN32
class RigPreviewGame : public zenith::Game {
    zenith::animation3d::Animator animator;
    zenith::RigInspector3D inspector;
    std::string name;
    std::unordered_map<std::string, unsigned int> textures;

public:
    RigPreviewGame(std::shared_ptr<const zenith::animation3d::Rig> rig, std::string name)
        : animator(std::move(rig)), name(std::move(name)) {}

    void init() override {
        for (const auto& part : animator.geometry().parts) {
            if (part.texturePath.empty() || textures.count(part.texturePath)) continue;
            std::string error;
            auto texture = zenith::TextureManager::loadBMP(part.texturePath, error);
            if (!texture.id) throw std::runtime_error(error);
            textures.emplace(part.texturePath, texture.id);
        }
        const auto window = zenith::activeGameWindow->getHwnd();
        SetWindowTextA(window, "Zenith Rig Inspector");
        if (!zenith::activeGameWindow->isStudioViewport()) ShowWindow(window, SW_MAXIMIZE);
    }

    void update(float dt) override {
        if (zenith::Input::isKeyPressed(zenith::KeyCode::Escape)) zenith::requestGameExit();
        inspector.update(dt);
    }

    void draw(zenith::Canvas& canvas) override {
        const auto& window = *zenith::activeGameWindow;
        inspector.draw(canvas, animator, name, window.getWidth(), window.getHeight(), false, 1, &textures);
    }

    void shutdown() override {
        for (const auto& item : textures) glDeleteTextures(1, &item.second);
        textures.clear();
    }
};
#endif

int main(int argc, char* argv[]) {
#ifdef _WIN32
    if (argc < 2 || argc > 3) return 1;
    std::string error;
    std::shared_ptr<const zenith::animation3d::Rig> rig;
    const bool package = zenith::character_model::isPackage(argv[1]);
    if (package) {
        if (argc != 2) return 1;
        rig = zenith::character_model::load(argv[1], error);
    } else {
        if (argc != 3) return 1;
        zenith::MeshData mesh;
        if (zenith::loadObjMesh(argv[1], mesh, error)) {
            std::ifstream input(argv[2]);
            if (input) rig = zenith::animation3d::load(input, mesh, error);
            else error = "Cannot open 3D animation: " + std::string(argv[2]);
        }
    }
    if (!rig) {
        std::cerr << error << '\n';
        return 1;
    }
    zenith::character_model::report(std::cout, argv[1], *rig);
    RigPreviewGame game(std::move(rig), std::filesystem::path(argv[1]).filename().string());
    try {
        zenith::runGameLoop(game);
    } catch (const std::exception& failure) {
        std::cerr << "Rig inspector: " << failure.what() << '\n';
        return 1;
    }
    return 0;
#else
    std::cerr << "The rig inspector requires Windows OpenGL.\n";
    return 1;
#endif
}
