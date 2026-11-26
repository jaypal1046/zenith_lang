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
        }
    }
    for(int cycle=0;cycle<3;++cycle) {
        Input::updateKey('W',true);Input::updateMouseDelta(40,20);
        ShowWindow(hwnd,SW_MINIMIZE);window.pollEvents();
        assert(window.isMinimized() && !window.hasFocus() && window.consumeFocusLoss());
        assert(!Input::isKeyDown(KeyCode::W) && Input::getMouseDeltaX()==0);
        ShowWindow(hwnd,SW_RESTORE);window.pollEvents();
        assert(!window.isMinimized() && window.getWidth()>0 && window.getHeight()>0);
    }
    window.shutdown();
    config.vsync=true;
    assert(window.initialize(config));
    checkSwapInterval(1);
    window.shutdown();
    std::cout<<"PASS: repeated focus/minimize/resize input resets, native minimize/restore, held-key repeat suppression and fresh key presses\n";
}
