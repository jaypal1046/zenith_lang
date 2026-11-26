// Exercise the unchanged demo as a consumer of SDK input; this is not a gameplay playthrough.
#define main zombie_demo_main
#include "../../examples/zombie_apocalypse/zombie_apocalypse_game.cpp"
#undef main
#include <cassert>

int main() {
    ZombieGame game;
    assert(game.window.getHwnd() && wglGetCurrentContext());
    game.window.pollEvents();
    game.paused=false;
    const HWND hwnd=game.window.getHwnd();
    constexpr float dt=1.0f/60;
    for(int cycle=0;cycle<10;++cycle) {
        Input::reset();
        const Vector3 before=game.playerPos;
        const float yaw=game.camYaw;
        SendMessageA(hwnd,WM_KEYDOWN,'W',0);
        Input::updateMouseDelta(10,2);
        game.update(dt);
        assert(std::hypot(game.playerPos.x-before.x,game.playerPos.z-before.z)>0.01f);
        assert(game.camYaw>yaw);

        const Vector3 stopped=game.playerPos;
        const float stoppedYaw=game.camYaw,stoppedPitch=game.camPitch;
        const int ammunition=game.weapons[game.activeWeapon].currentMag;
        Input::updateMouseButton(0,true);Input::updateMouseDelta(500,-400);
        SendMessageA(hwnd,WM_KILLFOCUS,0,0);
        assert(game.window.consumeFocusLoss());
        SendMessageA(hwnd,WM_KEYDOWN,'W',1LL<<30);
        game.update(dt);
        assert(game.playerPos.x==stopped.x && game.playerPos.z==stopped.z);
        assert(game.camYaw==stoppedYaw && game.camPitch==stoppedPitch);
        assert(game.weapons[game.activeWeapon].currentMag==ammunition);

        SendMessageA(hwnd,WM_KEYUP,'W',0);SendMessageA(hwnd,WM_KEYDOWN,'W',0);
        Input::updateMouseDelta(-10,-2);
        game.update(dt);
        assert(std::hypot(game.playerPos.x-stopped.x,game.playerPos.z-stopped.z)>0.01f);
        assert(game.camYaw<stoppedYaw);
    }
    std::cout<<"PASS: zombie demo consumes fresh movement/look, clears movement/fire/look on focus loss, ignores stale held-key repeats, and accepts fresh input over ten cycles\n";
}
