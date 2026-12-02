#define main zenith_interactive_example_main
#include "../../build/interactive_scene_3d.cpp"
#undef main
#include <cassert>

static void checkPauseMenu() {
    using namespace zenith;
    InteractiveScene3D scene;
    SceneGame host(scene);
    host.init();
    host.onFocusChanged(false);
    assert(!scene.paused);
    Input::reset();

    scene.setEntityPosition3D(scene.player, 1.8f, 0.36f, 6.0f);
    host.update(0.05f);
    assert(scene.panelInReach);
    assert(scene.playAnimation3D(scene.attendant, "greet", false, 0.0f));
    auto* mesh = scene.world.getMeshRenderer3D(scene.attendant);
    auto armHeight = [&] { return mesh->animator->geometry().vertices.at(36 * 12).y; };
    const float frozenArm = armHeight();
    const auto player = scene.character3D(scene.player);
    const float stoppedZ = player.z;
    scene.controlsEnabled = true;
    Input::updateKey('W', true);
    Input::updateKey(VK_ESCAPE, true);
    host.update(0.2f);
    assert(scene.paused && !scene.controlsEnabled && !scene.panelInReach);
    assert(!Input::isKeyDown(KeyCode::W) && player.moveInputZ == 0);

    Input::updateKey('E', true);
    Input::updateKey('W', true);
    Input::updateKey('2', true);
    Input::updateKey(VK_UP, true);
    Input::updateKey(VK_SPACE, true);
    host.update(0.2f);
    assert(scene.displayLightsOn && scene.mouseSensitivityPercent == 125);
    assert(player.z == stoppedZ && player.isGrounded && armHeight() == frozenArm);
    assert(scene.camera3D(scene.camera).rotationX == 0);

    Canvas canvas(80, 28);
    scene.render(canvas);
    std::string hud;
    for (const auto& row : canvas.buffer.grid) {
        for (const auto& cell : row) hud += cell;
        hud += '\n';
    }
    assert(hud.find("PAUSED") != std::string::npos && hud.find("Esc / Enter   Resume") != std::string::npos);
    assert(hud.find("Aim 125%") != std::string::npos && hud.find("WASD move") == std::string::npos);

    Input::endFrame();
    Input::updateKey(VK_RETURN, true);
    Input::updateKey('P', true);
    host.update(0.0f);
    assert(!scene.paused && !scene.controlsEnabled && !scene.captureNeedsPointer);
    host.update(0.2f);
    assert(player.z == stoppedZ && player.isGrounded && armHeight() != frozenArm);
    assert(scene.displayLightsOn && scene.camera3D(scene.camera).rotationX == 0);
    Input::updateKey('W', true);
    host.update(0.2f);
    assert(player.z < stoppedZ);

    auto camera = scene.camera3D(scene.camera);
    camera.rotationX = 0.15f;
    camera.rotationY = 0.25f;
    for (int cycle = 0; cycle < 3; ++cycle) {
        scene.controlsEnabled = true;
        Input::updateKey('W', true);
        Input::updateMouseDelta(180, -90);
        host.onFocusChanged(false);
        host.onFocusChanged(true);
        assert(scene.paused && !scene.controlsEnabled && !Input::isKeyDown(KeyCode::W));
        assert(player.moveInputZ == 0 && Input::getMouseDeltaX() == 0 && Input::getMouseDeltaY() == 0);
        const float beforeResume = player.z;
        Input::updateKey(VK_RETURN, true);
        host.update(0.0f);
        assert(!scene.paused && player.z == beforeResume);
        assert(camera.rotationX == 0.15f && camera.rotationY == 0.25f);
    }
    host.onFocusChanged(false);
    NativeWindow exitWindow;
    activeGameWindow = &exitWindow;
    Input::updateKey('Q', true);
    host.update(0.0f);
    assert(exitWindow.shouldClose());
    activeGameWindow = nullptr;
    host.shutdown();
    Input::reset();
}

static void checkPanelInteraction() {
    using namespace zenith;
    InteractiveScene3D scene;
    SceneGame host(scene);
    host.init();
    assert(scene.animationPlaying3D(scene.attendant));
    auto pressUse = [&] {
        Input::updateKey('E', true);
        host.update(0.0f);
        Input::endFrame();
        Input::updateKey('E', false);
    };

    Input::reset();
    scene.setEntityPosition3D(scene.player, 1.8f, 0.36f, 8.0f);
    pressUse();
    assert(!scene.panelInReach && scene.displayLightsOn);

    scene.setEntityPosition3D(scene.player, 1.8f, 0.36f, 6.0f);
    auto camera = scene.camera3D(scene.camera);
    camera.rotationY = 0.6f;
    pressUse();
    assert(!scene.panelInReach && scene.displayLightsOn);
    camera.rotationY = 0.0f;

    auto blocker = scene.spawnMesh("Blocker", "", "", 1.8f, 1.64f, 5.1f);
    scene.attachBoxCollider3D(blocker, 0.6f, 0.6f, 0.2f, false);
    pressUse();
    assert(!scene.panelInReach && scene.displayLightsOn);
    scene.world.destroyEntity(blocker);

    const auto hit = scene.raycastCamera3D(scene.camera, 2.5f, 1);
    assert(hit.hit && hit.entity == scene.lightPanel && std::fabs(hit.distance - 1.7f) < 0.001f);
    assert(!scene.raycastCamera3D(scene.camera, 2.5f, 2).hit);
    assert(!scene.raycastCamera3D(scene.camera, -1.0f, 1).hit);
    Input::updateKey('E', true);
    host.update(0.0f);
    assert(scene.panelInReach && !scene.displayLightsOn);
    assert(scene.attendantWaving && scene.animationPlaying3D(scene.attendant));
    assert(!scene.pointLight3D(scene.coolLight).enabled && !scene.pointLight3D(scene.warmLight).enabled);
    assert(scene.mesh3D(scene.lightPanel).tint.get() == "#ffae59");
    Input::endFrame();
    host.update(0.0f);
    assert(!scene.displayLightsOn);
    Input::updateKey('E', false);
    pressUse();
    assert(scene.displayLightsOn && scene.pointLight3D(scene.coolLight).enabled && scene.pointLight3D(scene.warmLight).enabled);
    for (int frame = 0; frame < 135; ++frame) {
        host.update(1.0f / 60.0f);
        Input::endFrame();
    }
    assert(!scene.attendantWaving && scene.animationPlaying3D(scene.attendant));
    host.onFocusChanged(false);
    assert(!scene.panelInReach);
    host.shutdown();
    Input::reset();
}

static void checkRotatedCameraParent() {
    using namespace zenith::game;
    Scene scene;
    auto parent = scene.spawnMesh("Parent", "", "", 4, 0, 3);
    scene.transform3D(parent).rotationY = 1.5707963f;
    auto camera = scene.spawnCamera3D("Camera", 0, 1, 2, 60, true);
    assert(scene.setParent(camera, parent));
    auto target = scene.spawnMesh("Target", "", "", 2, 1, 3);
    scene.attachBoxCollider3D(target, 1, 1, 1, false);
    const auto hit = scene.raycastCamera3D(camera, 5, 1);
    assert(hit.hit && hit.entity == target && std::fabs(hit.distance - 3.5f) < 0.001f);
}

static void checkAimSettings() {
    using namespace zenith;
    InteractiveScene3D scene;
    SceneGame host(scene);
    host.init();
    Input::reset();
    auto press = [&](int key) {
        Input::updateKey(key, true);
        host.update(0.0f);
        Input::endFrame();
        Input::updateKey(key, false);
    };

    assert(!scene.controlsEnabled && scene.mouseSensitivityPercent == 100 && !scene.invertMouseY);
    Input::updateKey('1', true);
    host.update(0.0f);
    Input::endFrame();
    host.update(0.0f);
    assert(scene.mouseSensitivityPercent == 75);
    Input::updateKey('1', false);
    for (int i = 0; i < 6; ++i) press('1');
    assert(scene.mouseSensitivityPercent == 25);
    for (int i = 0; i < 12; ++i) press('2');
    assert(scene.mouseSensitivityPercent == 250);
    press('3');
    assert(scene.invertMouseY);

    auto camera = scene.camera3D(scene.camera);
    Input::updateKey(VK_UP, true);
    host.update(0.1f);
    assert(std::fabs(static_cast<float>(camera.rotationX) - 0.15f) < 0.001f);
    Input::reset();
    camera.rotationX = 0.0f;
    scene.controlsEnabled = true;
    Input::updateMouseDelta(100, 100);
    host.update(0.0f);
    assert(std::fabs(static_cast<float>(camera.rotationY) + 0.625f) < 0.001f);
    assert(std::fabs(static_cast<float>(camera.rotationX) - 0.625f) < 0.001f);
    Input::endFrame();
    press('0');
    assert(scene.mouseSensitivityPercent == 100 && !scene.invertMouseY);
    host.shutdown();
    Input::reset();
}

static void checkAimSettingsPersistence() {
    using namespace zenith;
    namespace fs = std::filesystem;
    const auto stamp = std::chrono::steady_clock::now().time_since_epoch().count();
    const auto directory = fs::temp_directory_path() / ("zenith-motor-hall-aim-" + std::to_string(stamp));
    assert(fs::create_directory(directory));
    const auto path = directory / "aim.cfg";

    auto runSession = [&](int sensitivity, bool inverted, std::initializer_list<int> adjustments) {
        InteractiveScene3D scene;
        scene.aimSettingsPath = path.string();
        SceneGame host(scene);
        host.init();
        assert(scene.mouseSensitivityPercent == sensitivity && scene.invertMouseY == inverted);
        for (int key : adjustments) {
            Input::updateKey(key, true);
            host.update(0.0f);
            Input::endFrame();
            Input::updateKey(key, false);
        }
        host.shutdown();
        assert(!scene.aimSettingsChanged);
        Input::reset();
    };

    Input::reset();
    runSession(100, false, {});
    assert(!fs::exists(path));
    runSession(100, false, {'2', '3'});
    assert(fs::is_regular_file(path));
    assert((!game::AimSettings3D{300, true}.save(path)));
    runSession(125, true, {'0'});
    runSession(100, false, {});

    {
        std::ofstream malformed(path);
        malformed << "zenith-aim-v1 800 1\n";
    }
    runSession(100, false, {});
    assert(fs::remove(path));
    assert(fs::remove(directory));
}

int main() {
    using namespace zenith;
    checkPauseMenu();
    checkPanelInteraction();
    checkRotatedCameraParent();
    checkAimSettings();
    checkAimSettingsPersistence();
    InteractiveScene3D scene;SceneGame host(scene);host.init();
    auto player = scene.character3D(scene.player);
    constexpr float step = 1.0f / 60;
    auto advance = [&](int frames) {
        for (int i = 0; i < frames; ++i) {
            host.update(step);
            Input::endFrame();
        }
    };
    assert(!scene.controlsEnabled);
    Input::reset();
    Input::updateKey('P', true);
    host.update(0.0f);
    assert(!scene.controlsEnabled && scene.captureNeedsPointer);
    Input::reset();
    assert(scene.world.parentOf(scene.camera) == scene.player);
    Input::reset();
    advance(5);
    assert(player.isGrounded);
    Input::updateKey('W',true);
    advance(25);
    assert(player.z < 5.5f && player.z > 4.0f);
    advance(160);
    assert(player.z > 0.82f && player.z < 0.94f);

    // Jump from the floor, then verify the controller settles on it again.
    Input::reset();
    const float groundedY = player.y;
    Input::updateKey(VK_SPACE, true);
    advance(12);
    assert(!player.isGrounded && player.y > groundedY + 0.5f);
    Input::updateKey(VK_SPACE, false);
    advance(100);
    assert(player.isGrounded && std::fabs(static_cast<float>(player.y) - groundedY) < 0.02f);

    // Facing east, W should stop at the east wall even when looking almost straight up.
    auto camera = scene.camera3D(scene.camera);
    camera.rotationY = -1.5707963f;
    camera.rotationX = 1.4f;
    Input::updateKey('W', true);
    Input::updateKey(VK_SHIFT, true);
    advance(180);
    assert(player.x > 9.30f && player.x < 9.45f);
    assert(player.isGrounded && std::fabs(static_cast<float>(player.y) - groundedY) < 0.02f);
    Input::reset();
    camera.rotationY = 0.0f;
    camera.rotationX = 0.0f;
    Input::updateKey(VK_RIGHT, true);
    host.update(0.1f);
    assert(!scene.controlsEnabled);
    assert(std::fabs(static_cast<float>(scene.camera3D(scene.camera).rotationY)+0.15f)<0.001f);
    scene.camera3D(scene.camera).rotationY = 0.0f;
    Input::updateKey(VK_RIGHT, false);
    scene.controlsEnabled=true;
    Input::endFrame();Input::updateMouseDelta(100,-100);
    host.update(0.01f);
    assert(std::fabs(static_cast<float>(scene.camera3D(scene.camera).rotationY)+0.25f)<0.001f);
    assert(std::fabs(static_cast<float>(scene.camera3D(scene.camera).rotationX)-0.25f)<0.001f);
    const float firstYaw = camera.rotationY;
    const float firstPitch = camera.rotationX;
    Input::endFrame();Input::updateMouseDelta(100,-100);
    host.update(0.1f);
    assert(std::fabs(static_cast<float>(camera.rotationY) - firstYaw + 0.25f) < 0.001f);
    assert(std::fabs(static_cast<float>(camera.rotationX) - firstPitch - 0.25f) < 0.001f);
    scene.mouseSensitivityPercent = 200;
    scene.invertMouseY = true;
    Input::endFrame();Input::updateMouseDelta(0,-100);
    host.update(0.0f);
    assert(std::fabs(static_cast<float>(camera.rotationX)) < 0.001f);
    assert(scene.lookCamera3D(scene.camera, 10000.0f, 10000.0f, 0.005f, false));
    assert(std::fabs(static_cast<float>(camera.rotationY)) <= 3.141593f);
    assert(static_cast<float>(camera.rotationX) < 0 && static_cast<float>(camera.rotationX) > -1.5708f);
    const float clampedPitch = camera.rotationX;
    assert(!scene.lookCamera3D(scene.camera, 0.0f, std::numeric_limits<float>::infinity(), 0.005f, false));
    assert(static_cast<float>(camera.rotationX) == clampedPitch);
    host.onFocusChanged(false);
    assert(!scene.controlsEnabled);
    assert(!scene.captureNeedsPointer);
    assert(player.moveInputX == 0 && player.moveInputZ == 0);
    host.shutdown();assert(!scene.controlsEnabled);
    std::cout<<"PASS: Zenith-authored pause, resume and quit, interaction, saved aim settings, collision, and input lifecycle\n";
}
