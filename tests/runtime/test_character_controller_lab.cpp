#define main zenith_lab_main
#include "../../build/character_controller_lab.cpp"
#undef main
#include <cassert>

int main() {
    using namespace zenith;
    CharacterControllerLab scene;
    scene.load();
    auto tick = [&](int frames) {
        for (int i = 0; i < frames; ++i) {
            scene.updateFrame(1.0f / 60.0f);
            Input::endFrame();
        }
    };
    tick(12);
    assert(scene.grounded && scene.motion == "idle");
    const auto start = scene.world.getTransform3D(scene.controller)->position;
    Input::updateKey('W', true);
    tick(16);
    const auto walking = scene.world.getTransform3D(scene.controller)->position;
    assert(scene.motion == "walk" && walking.z < start.z - 0.3f);
    assert(std::fabs(scene.world.getTransform3D(scene.model)->rotation.y) > 1.0f);
    Input::updateKey(16, true); // Win32 Shift
    tick(16);
    assert(scene.motion == "run" && scene.speedSquared > 20.0f);
    Input::updateKey('W', false);
    Input::updateKey(16, false);
    tick(20);
    assert(scene.motion == "idle" && scene.speedSquared < 0.05f);
    Input::updateKey(32, true); // Space
    tick(8);
    assert(!scene.grounded && scene.motion == "airborne");
    Input::updateKey(32, false);
    tick(90);
    assert(scene.grounded && scene.motion == "idle");
    auto camera = scene.world.getTransform3D(scene.camera);
    auto player = scene.world.getTransform3D(scene.controller);
    assert(std::fabs(camera->position.z - player->position.z - 5.7f) < 0.1f);
    std::cout << "PASS: input, grounded acceleration, walk/run transitions, jump/landing, and chase camera\n";
}
