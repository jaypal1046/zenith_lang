#define ZENITH_DEV_RIG_INSPECTOR
#include "zenith/game/zenith_game.h"
#include <cassert>

int main() {
    using namespace zenith;
    game::Scene scene;
    scene.autoRenderWorld3D = true;
    scene.autoRenderWorld2D = false;
    scene.spawnCamera3D("Camera", 0, 1, 4, 50, true);
    const auto entity = scene.spawnMesh("Attendant", "examples/assets/sdk/attendant.obj", "", 0, 0, 0);
    assert(scene.bindAnimation3D(entity, "examples/assets/sdk/attendant.zanim"));
    assert(scene.playAnimation3D(entity, "walk", true, 0));
    const auto& animator = *scene.world.getMeshRenderer3D(entity)->animator;
    NativeWindow window;
    WindowConfig config;
    config.title = "Zenith / Rig Inspector Check";
    config.width = 960;
    config.height = 540;
    assert(window.initialize(config));
    const int width = window.getWidth(), height = window.getHeight();
    glViewport(0, 0, width, height);
    glMatrixMode(GL_PROJECTION);
    glLoadIdentity();
    glOrtho(0, width, height, 0, -1, 1);
    glMatrixMode(GL_MODELVIEW);
    glLoadIdentity();
    Canvas canvas(width / 8, height / 20, true);
    RigInspector3D inspector;
    const int viewWidth = width - static_cast<int>(std::clamp(width * 0.29f, 205.0f, 290.0f)) - 28;
    const int footer = height - 104;
    using Pixel = std::array<unsigned char, 4>;
    auto pixel = [&](int x, int y) {
        Pixel rgba{};
        glReadPixels(x, height - y - 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, rgba.data());
        return rgba;
    };
    auto model = [&] {
        std::vector<Pixel> pixels(static_cast<size_t>(viewWidth) * (height - 169));
        glReadPixels(12, 114, viewWidth, height - 169, GL_RGBA, GL_UNSIGNED_BYTE, pixels.data());
        return pixels;
    };
    auto draw = [&] { inspector.draw(canvas, animator, "Attendant", width, height, false); };
    auto click = [&](int x, int y) {
        Input::updateMousePosition(x, y);
        Input::updateMouseButton(0, true);
        draw();
        Input::updateMouseButton(0, false);
        Input::endFrame();
        draw();
    };
    draw();
    const int rowRight = width - 26;
    const auto rootSelected = pixel(rowRight, 90);
    const auto bindPose = model();
    int markerX = -1, markerY = -1;
    for (int y = height - 170; y >= 0 && markerX < 0; --y) {
        for (int x = 0; x < viewWidth; ++x) {
            const auto& p = bindPose[static_cast<size_t>(y) * viewWidth + x];
            if (p[0] >= 132 && p[0] <= 138 && p[1] >= 234 && p[2] >= 252) {
                markerX = 12 + x;
                markerY = height - 115 - y;
                break;
            }
        }
    }
    assert(markerX >= 0 && markerY >= 0);
    click(markerX, markerY);
    assert(pixel(rowRight, 90) != rootSelected);
    for (int i = 0; i < 3; ++i) click(58, footer + 12); // Bind pose, idle, greet, walk.
    click(12 + viewWidth / 2, footer + 38);
    const auto scrubbed = model();
    assert(scrubbed != bindPose);
    click(12 + viewWidth / 4, footer + 38);
    assert(model() != scrubbed);
    const auto beforeRotation = model();
    click(30, footer + 78);
    assert(model() != beforeRotation);
    click(rowRight, footer + 78);
    assert(model() == beforeRotation);
    assert(animator.clipTime() == 0 && animator.currentClip()->name == "walk");

    click(width - 72, 25);
    const auto movementIdle = model();
    Input::updateKey('W', true);
    for (int i = 0; i < 30; ++i) inspector.update(1.0f / 60.0f);
    Input::updateKey('W', false);
    draw();
    assert(model() != movementIdle && glGetError() == GL_NO_ERROR);
    click(width - 72, 25);
    assert(model() == beforeRotation);

    activeGameWindow = &window;
    SceneGame host(scene);
    host.init();
    const auto toggle = [&](float dt) {
        Input::updateKey(VK_F3, true);
        host.update(dt);
        Input::updateKey(VK_F3, false);
        Input::endFrame();
    };
    toggle(0);
    host.draw(canvas);
    const auto live = model();
    host.update(0.125f);
    host.draw(canvas);
    assert(animator.clipTime() == 0.125 && live != model());
    toggle(0);
    host.draw(canvas);
    assert(pixel(rowRight, 90) != rootSelected && glGetError() == GL_NO_ERROR);
    host.shutdown();
    activeGameWindow = nullptr;
    window.shutdown();
    std::cout << "PASS: viewport picking, walk scrubbing, preview rotation reset, and live F3 animation\n";
}
