#include "zenith/game/zenith_game.h"
#include <cassert>
#include <limits>

int main() {
    using namespace zenith;
    auto& language=InputState::getInstance();
    Input::reset();Input::updateKey('W',true);
    assert(language.isKeyPressed("w") && _zenith_builtin_isKeyPressed("W") && language.wasKeyPressed("w"));
    language.beginFrame();Input::updateKey('W',true);
    assert(Input::isKeyDown(KeyCode::W) && !language.wasKeyPressed("w"));
    Input::reset();language.setKeyPressed("Space",true);language.setKeyPressed("Space",false);
    assert(!Input::isKeyDown(KeyCode::Space) && Input::isKeyPressed(KeyCode::Space) && Input::wasKeyReleased(KeyCode::Space));
    assert(language.wasKeyPressed("Space") && _zenith_builtin_wasKeyReleased("Space"));
    language.beginFrame();assert(!language.wasKeyPressed("Space") && !language.wasKeyReleased("Space"));
    Input::updateKey(37,true);assert(language.getAxis("ArrowLeft","ArrowRight")==-1);
    language.setKeyPressed("right",true);assert(Input::isKeyDown(KeyCode::Right) && language.getAxis("left","right")==0);
    Input::updateKey(37,false);assert(language.getAxis("ArrowLeft","ArrowRight")==1);
    Input::updateMouseButton(0,true);
    assert(language.isKeyPressed("MouseLeft") && language.wasKeyPressed("MouseLeft"));
    language.setKeyPressed("MouseLeft",false);assert(!Input::isMouseButtonDown(MouseButton::Left));
    Input::updateMouseDelta(15,-3);Input::updateMouseWheel(0.5f);
    assert(_zenith_builtin_getMouseDeltaX()==15 && _zenith_builtin_getMouseDeltaY()==-3 && _zenith_builtin_getMouseWheel()==0.5f);
    language.setMousePos(3,4);assert(Input::getMouseX()==24 && Input::getMouseY()==80 && language.getMouseX()==3 && language.getMouseY()==4);
    Input::reset();assert(!language.isKeyPressed("right") && getMouseDeltaX()==0 && getMouseWheel()==0);
    const int heldKeys[] = {'W',VK_UP,VK_SHIFT,VK_LBUTTON};
    for(int key : heldKeys) Input::updateKey(key,true);
    Input::reset();
    for(int key : heldKeys) {
        const auto code=static_cast<KeyCode>(key);
        assert(!Input::isKeyDown(code) && !Input::isKeyPressed(code) && !Input::wasKeyReleased(code));
    }
    Input::updateKey('W',true);
    assert(Input::isKeyDown(KeyCode::W) && Input::isKeyPressed(KeyCode::W));
    Input::reset();
    assert(!isWindowFocused() && !setMouseCaptured(true) && setMouseCaptured(false));requestGameExit();
    game::Scene scene;
    auto camera=scene.spawnCamera3D("Camera",0,0,0,60,true);
    assert(scene.moveCamera3DLocal(camera,0,0,1));assert(static_cast<float>(scene.camera3D(camera).z)==-1);
    scene.camera3D(camera).rotationY=3.14159265f/2;
    assert(scene.moveCamera3DLocal(camera,0,0,1));assert(std::fabs(static_cast<float>(scene.camera3D(camera).x)+1)<0.001f);
    scene.camera3D(camera).rotationY=0;scene.camera3D(camera).rotationX=3.14159265f/2;
    assert(scene.moveCamera3DLocal(camera,0,0,1));assert(std::fabs(static_cast<float>(scene.camera3D(camera).y)-1)<0.001f);
    assert(!scene.moveCamera3DLocal(game::EntityId::invalid(),1,0,0));
    assert(!scene.moveCamera3DLocal(camera,std::numeric_limits<float>::quiet_NaN(),0,0));
    struct Lifecycle:game::Scene {
        int loads=0,focus=0,stops=0;
        void onLoad() override {++loads;}
        void onFocusChanged(bool) override {++focus;}
        void onShutdown() override {++stops;}
    } lifecycle;
    SceneGame host(lifecycle);host.init();host.onFocusChanged(false);host.shutdown();host.shutdown();
    assert(lifecycle.loads==1 && lifecycle.focus==1 && lifecycle.stops==1);
    std::cout<<"PASS: one native/language input store, quick tap edges, repeat suppression, arrow aliases, mouse buttons/delta/wheel, legacy mouse units, camera-local movement, lifecycle callbacks\n";
}
