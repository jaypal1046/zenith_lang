#include "zenith_runtime.h"
#include <fstream>

int main() {
    using namespace zenith;
    constexpr int width = 640, height = 360, fps = 24;
    NativeWindow window;
    WindowConfig config;
    config.width = width;
    config.height = height;
    config.title = "The Last Lantern";
    if (!window.initialize(config) || !wglGetCurrentContext()) return 1;
    glViewport(0, 0, width, height);
    glClearColor(0.045f, 0.075f, 0.125f, 1);
    glPixelStorei(GL_PACK_ALIGNMENT, 1);

    game::Scene scene;
    auto actor = scene.spawnMesh("Keeper", "examples/assets/sdk/attendant.obj", "", 0, 0, 0);
    scene.mesh3D(actor).tint = "#acd4f5";
    if (!scene.bindAnimation3D(actor, "examples/assets/sdk/attendant.zanim") ||
        !scene.playAnimation3D(actor, "idle", true, 0)) return 2;
    auto box = [&](const char* name, float x, float y, float z, float sx, float sy, float sz, const char* color) {
        auto entity = scene.spawnMesh(name, "examples/assets/sdk/room_box.obj", "", x, y, z);
        scene.world.getTransform3D(entity)->scale = {sx, sy, sz};
        scene.mesh3D(entity).tint = color;
        return entity;
    };
    box("Deck", 0, -0.19f, 0, 6, 0.18f, 7, "#254057");
    box("Pedestal", 1.05f, 0.35f, -0.15f, 0.23f, 0.46f, 0.23f, "#526883");
    auto lantern = box("Lantern", 1.05f, 0.99f, -0.15f, 0.17f, 0.18f, 0.17f, "#35516f");
    for (int i = -4; i <= 4; ++i)
        box("Distant towers", i * 1.25f, 0, -3.5f, 0.24f, 0.7f + (i*i % 7) * 0.17f, 0.24f, "#1d3450");
    auto camera = scene.spawnCamera3D("Camera", 0, 1, 5, 46, true);
    scene.spawnDirectionalLight3D("Moon", 0, 0, 0, -0.45f, -0.7f, -1, "#9cc9ff", 0.72f, false);
    auto beacon = scene.spawnPointLight3D("Beacon light", 1.05f, 1.1f, 0.1f, "#ffad45", 1.4f, 6);
    scene.pointLight3D(beacon).enabled = false;
    WorldRenderer3D renderer;
    std::ofstream frames("build/lantern/frames.rgb", std::ios::binary);
    std::vector<char> pixels(width * height * 3);
    for (int frame = 0; frame < 16 * fps; ++frame) {
        const float t = frame / float(fps);
        const float progress = std::clamp((t - 1) / 5, 0.0f, 1.0f);
        auto& keeper = *scene.world.getTransform3D(actor);
        keeper.position.x = -1.5f + 1.75f * progress;
        keeper.position.y = progress > 0 && progress < 1 ? 0.045f * std::abs(std::sin(t * 12)) : 0;
        if (frame == 7 * fps || frame == 12 * fps)
            if (!scene.playAnimation3D(actor, "greet", false, 0.2f)) return 3;
        if (frame == 9 * fps) {
            scene.pointLight3D(beacon).enabled = true;
            scene.mesh3D(lantern).tint = "#ffc357";
        }
        auto& shot = *scene.world.getTransform3D(camera);
        shot.position = t < 6 ? decltype(shot.position){0, 1.15f, 5.7f - t * 0.19f}
            : t < 11 ? decltype(shot.position){0.62f, 1.1f, 3.45f}
            : decltype(shot.position){0.28f, 1.15f, 4.45f + (t - 11) * 0.18f};
        scene.updateFrame(1.0f / fps);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        if (!renderer.draw(scene.world)) return 4;
        glReadPixels(0, 0, width, height, GL_RGB, GL_UNSIGNED_BYTE, pixels.data());
        if (glGetError() != GL_NO_ERROR) return 5;
        frames.write(pixels.data(), pixels.size());
    }
    return frames ? 0 : 6;
}
