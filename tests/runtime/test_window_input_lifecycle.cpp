#include "zenith/game/zenith_window.h"
#include <cassert>

int main() {
    using namespace zenith;
    NativeWindow window;
    WindowConfig config;config.title="Zenith / Window Input Lifecycle Check";
    config.vsync=false;
    assert(window.initialize(config));
    auto checkSwapInterval=[](int expected) {
        const auto address=wglGetProcAddress("wglGetSwapIntervalEXT");
        const auto value=reinterpret_cast<std::intptr_t>(address);
        if(value>3 || value<-1) {
            assert(reinterpret_cast<int (WINAPI*)()>(address)()==expected);
            std::cout<<"PASS: native swap interval "<<expected<<"\n";
        } else std::cout<<"SKIP: swap interval query unavailable\n";
    };
    checkSwapInterval(0);
    const HWND hwnd=window.getHwnd();
    assert(hwnd);
    window.pollEvents();
    window.consumeFocusLoss();
    for(int cycle=0;cycle<10;++cycle) {
        SendMessageA(hwnd,WM_KEYDOWN,'W',0);
        assert(Input::isKeyDown(KeyCode::W));
        Input::endFrame();
        SendMessageA(hwnd,WM_KEYDOWN,'W',1LL<<30);
        assert(Input::isKeyDown(KeyCode::W) && !Input::isKeyPressed(KeyCode::W));
        SendMessageA(hwnd,WM_KILLFOCUS,0,0);
        assert(window.consumeFocusLoss() && !Input::isKeyDown(KeyCode::W));
        SendMessageA(hwnd,WM_KEYDOWN,'W',1LL<<30);
        assert(!Input::isKeyDown(KeyCode::W) && !Input::isKeyPressed(KeyCode::W));
        SendMessageA(hwnd,WM_KEYUP,'W',0);
        SendMessageA(hwnd,WM_KEYDOWN,'W',0);
        assert(Input::isKeyDown(KeyCode::W) && Input::isKeyPressed(KeyCode::W));

        for(UINT message : {WM_SIZE,WM_ENTERSIZEMOVE,WM_EXITSIZEMOVE}) {
            Input::updateKey('W',true);Input::updateMouseButton(0,true);
            Input::updateMouseDelta(80,-40);Input::updateMouseWheel(1);
            SendMessageA(hwnd,message,message==WM_SIZE ? SIZE_MINIMIZED : 0,0);
            assert(window.consumeFocusLoss());
            assert(!Input::isKeyDown(KeyCode::W) && !Input::isMouseButtonDown(MouseButton::Left));
            assert(Input::getMouseDeltaX()==0 && Input::getMouseDeltaY()==0 && Input::getMouseWheel()==0);
            if (message == WM_ENTERSIZEMOVE) {
                SendMessageA(hwnd, WM_KEYDOWN, 'W', 0);
                SendMessageA(hwnd, WM_LBUTTONDOWN, 0, MAKELPARAM(20, 20));
                SendMessageA(hwnd, WM_MOUSEWHEEL, MAKEWPARAM(0, 120), 0);
                assert(!Input::isKeyDown(KeyCode::W) && !Input::isMouseButtonDown(MouseButton::Left));
                assert(Input::getMouseWheel() == 0 && !window.captureMouse(true));
            }
        }
    }
    for (UINT message : {WM_ACTIVATE, WM_CANCELMODE}) {
        Input::updateKey('W', true);
        Input::updateMouseDelta(50, 20);
        Sleep(20);
        SendMessageA(hwnd, message, 0, 0);  // WA_INACTIVE for WM_ACTIVATE.
        window.pollEvents();
        assert(window.consumeFocusLoss() && !Input::isKeyDown(KeyCode::W));
        assert(Input::getMouseDeltaX() == 0 && window.getDeltaTime() == 0);
    }
    for(int cycle=0;cycle<3;++cycle) {
        Input::updateKey('W',true);Input::updateMouseDelta(40,20);
        ShowWindow(hwnd,SW_MINIMIZE);window.pollEvents();
        assert(window.isMinimized() && !window.hasFocus() && window.consumeFocusLoss());
        assert(!Input::isKeyDown(KeyCode::W) && Input::getMouseDeltaX()==0);
        ShowWindow(hwnd,SW_RESTORE);window.pollEvents();
        assert(!window.isMinimized() && window.getWidth()>0 && window.getHeight()>0);
        const int oldWidth = window.getWidth(), oldHeight = window.getHeight();
        assert(SetWindowPos(hwnd, nullptr, 0, 0, 720 + 40 * cycle, 480 + 20 * cycle,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE));
        window.pollEvents();
        assert(window.getWidth() != oldWidth && window.getHeight() != oldHeight);
    }
    window.shutdown();
    config.vsync=true;
    assert(_putenv_s("ZENITH_STUDIO_SCENE", "test-scene.tsv") == 0);
    assert(window.initialize(config));
    checkSwapInterval(1);
    const HWND studioGame = window.getHwnd();
    assert(window.isStudioControlled());
    for (int cycle = 0; cycle < 3; ++cycle) {
        SendMessageA(studioGame, WM_KEYDOWN, 'W', 0);
        Input::updateMouseDelta(35, -25);
        SendMessageA(studioGame, WM_APP + 1, 1, 0);
        assert(window.studioPaused());
        SendMessageA(studioGame, WM_KEYDOWN, 'W', 0);
        SendMessageA(studioGame, WM_RBUTTONDOWN, 0, MAKELPARAM(20, 20));
        SendMessageA(studioGame, WM_MOUSEWHEEL, MAKEWPARAM(0, 120), 0);
        SendMessageA(studioGame, WM_APP + 2, 0, 0);
        assert(window.consumeStudioStep() && !window.consumeStudioStep());
        assert(!Input::isKeyDown(KeyCode::W) && !Input::isMouseButtonDown(MouseButton::Right));
        assert(Input::getMouseDeltaX() == 0 && Input::getMouseDeltaY() == 0 && Input::getMouseWheel() == 0);
        assert(!window.captureMouse(true));
        Sleep(20);
        SendMessageA(studioGame, WM_APP + 1, 0, 0);
        window.pollEvents();
        assert(!window.studioPaused() && window.getDeltaTime() == 0);
        SendMessageA(studioGame, WM_KEYDOWN, 'W', 1LL << 30);
        assert(!Input::isKeyDown(KeyCode::W));
        SendMessageA(studioGame, WM_KEYDOWN, 'W', 0);
        assert(Input::isKeyDown(KeyCode::W) && Input::isKeyPressed(KeyCode::W));
        SendMessageA(studioGame, WM_KEYUP, 'W', 0);
    }
    window.shutdown();
    std::cout<<"PASS: focus and modal input resets, resize input suppression, native minimize/restore, and Studio pause, step and resume\n";
}
