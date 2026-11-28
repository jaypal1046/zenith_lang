#include "zenith/game/zenith_game.h"
#include "zenith/game/zenith_rig_inspector.h"
#include <iostream>

#ifdef _WIN32
class RigPreviewGame : public zenith::Game {
    zenith::animation3d::Animator animator;
    zenith::RigInspector3D inspector;
    std::string name;

public:
    RigPreviewGame(std::shared_ptr<const zenith::animation3d::Rig> rig, std::string name)
        : animator(std::move(rig)), name(std::move(name)) {}

    void init() override {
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
        inspector.draw(canvas, animator, name, window.getWidth(), window.getHeight(), false);
    }
};
#endif

int main(int argc, char* argv[]) {
#ifdef _WIN32
    if (argc != 3) return 1;
    zenith::MeshData mesh;
    std::string error;
    if (!zenith::loadObjMesh(argv[1], mesh, error)) {
        std::cerr << error << '\n';
        return 1;
    }
    std::ifstream input(argv[2]);
    if (!input) {
        std::cerr << "Cannot open 3D animation: " << argv[2] << '\n';
        return 1;
    }
    auto rig = zenith::animation3d::load(input, mesh, error);
    if (!rig) {
        std::cerr << argv[2] << ':' << error << '\n';
        return 1;
    }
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
