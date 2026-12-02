#include "zenith/game/zenith_window.h"
#include <cassert>
#include <thread>

static int captureForCheck(zenith::NativeWindow& window, const char* phase) {
    if (window.captureMouse(true)) return 0;
    const DWORD error = GetLastError();
    std::cerr << phase << " mouse capture failed: Win32 error=" << error
              << ", focused=" << window.hasFocus() << ", minimized=" << window.isMinimized()
              << ", hwnd=" << window.getHwnd() << ", foreground=" << GetForegroundWindow() << '\n';
    if (error == ERROR_ACCESS_DENIED) {
        RECT existing{};
        if (GetClipCursor(&existing) && !ClipCursor(&existing) && GetLastError() == ERROR_ACCESS_DENIED) {
            std::cerr << "Desktop denied a direct ClipCursor call with unchanged bounds\n";
            return 2;
        }
    }
    return error == ERROR_NOT_READY ? 2 : 1;
}

static int runPhysicalCheck(zenith::NativeWindow& window) {
    using namespace zenith;
    const HWND hwnd = window.getHwnd();
    constexpr auto stepTimeout = std::chrono::seconds(45);
    auto poll = [&] {
        window.pollEvents();
        if (window.shouldClose() || Input::isKeyPressed(KeyCode::Escape)) {
            window.requestClose();
            std::cerr << "Physical check cancelled\n";
            return false;
        }
        return true;
    };
    auto waitForCapture = [&](bool returning) {
        SetWindowTextA(hwnd, "Zenith: hover inside and press P to capture | Esc cancels");
        if (returning) std::cout << "Alt-Tab back. ";
        std::cout << "Move the pointer well inside the window, then press P. Esc cancels.\n" << std::flush;
        const auto deadline = std::chrono::steady_clock::now() + stepTimeout;
        while (std::chrono::steady_clock::now() < deadline) {
            if (!poll()) return 2;
            window.consumeFocusLoss();
            if (window.hasFocus() && Input::isKeyPressed(KeyCode::P)) {
                POINT cursor{};
                RECT client{};
                if (!GetCursorPos(&cursor) || !ScreenToClient(hwnd, &cursor) || !GetClientRect(hwnd, &client)) {
                    std::cerr << "Could not read the cursor position\n";
                    return 1;
                }
                // Keep away from the DPI-adjusted confinement edges so starting capture does not clamp the pointer.
                InflateRect(&client, -8, -8);
                if (!PtInRect(&client, cursor)) {
                    std::cout << "Move the pointer farther inside the window and press P again.\n" << std::flush;
                } else {
                    if (returning && Input::isKeyDown(KeyCode::W)) {
                        std::cerr << "W is still active on return. Release it before recapturing.\n";
                        return 1;
                    }
                    return captureForCheck(window, returning ? "Physical focus recovery" : "Physical start");
                }
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(8));
        }
        std::cerr << "Timed out waiting for P inside the focused window\n";
        return 2;
    };

    if (int result = waitForCapture(false)) return result;
    for (int cycle = 0; cycle < 3; ++cycle) {
        SetWindowTextA(hwnd, "Zenith: move the mouse, hold W, then Alt-Tab away | Esc cancels");
        std::cout << "Cycle " << cycle + 1 << "/3: move the mouse, hold W for a moment, then Alt-Tab away.\n" << std::flush;
        const auto deadline = std::chrono::steady_clock::now() + stepTimeout;
        bool sawMotion = false, sawHeldKey = false, wentAway = false;
        while (std::chrono::steady_clock::now() < deadline) {
            if (!poll()) return 2;
            if (window.consumeFocusLoss() && !window.hasFocus()) {
                wentAway = true;
                break;
            }
            if (!window.isMouseCaptured()) {
                std::cerr << "Mouse capture ended before the foreground switch\n";
                return 2;
            }
            sawMotion |= Input::getMouseDeltaX() != 0 || Input::getMouseDeltaY() != 0;
            sawHeldKey |= Input::isKeyDown(KeyCode::W);
            std::this_thread::sleep_for(std::chrono::milliseconds(8));
        }
        if (!sawMotion || !sawHeldKey || !wentAway) {
            std::cerr << "Physical motion, W, and a foreground switch are required in each cycle\n";
            return 2;
        }
        if (window.isMouseCaptured() || Input::isKeyDown(KeyCode::W) ||
            Input::getMouseDeltaX() != 0 || Input::getMouseDeltaY() != 0) {
            std::cerr << "Focus loss did not clear capture and input\n";
            return 1;
        }
        if (int result = waitForCapture(true)) return result;
    }
    window.captureMouse(false);
    std::cout << "PASS: three physical raw mouse and foreground switch cycles\n";
    return 0;
}

int main(int argc,char** argv) {
    using namespace zenith;
    const auto user32=GetModuleHandleA("user32.dll");
    const auto makeDpiAware=reinterpret_cast<BOOL (WINAPI*)()>(GetProcAddress(user32,"SetProcessDPIAware"));
    bool soak=false, physical=false;
    for(int i=1;i<argc;++i) {
        const std::string argument=argv[i];
        if(argument=="--dpi-aware") assert(makeDpiAware && makeDpiAware());
        else if(argument=="--soak") soak=true;
        else if(argument=="--physical") physical=true;
        else return 1;
    }
    if (soak && physical) {
        std::cerr << "Choose either --physical or --soak\n";
        return 1;
    }
    NativeWindow window;
    assert(!window.captureMouse(true));
    assert(GetLastError()==ERROR_INVALID_WINDOW_HANDLE);
    WindowConfig config;config.title=physical ? "Zenith / Physical Mouse Check" : "Zenith / Mouse Capture Check";
    config.width=640;config.height=360;
    assert(window.initialize(config));
    HWND hwnd=window.getHwnd();assert(hwnd);
    if (physical) return runPhysicalCheck(window);

    const auto getPhysicalCursor=reinterpret_cast<BOOL (WINAPI*)(LPPOINT)>(GetProcAddress(user32,"GetPhysicalCursorPos"));
    const auto setPhysicalCursor=reinterpret_cast<BOOL (WINAPI*)(int,int)>(GetProcAddress(user32,"SetPhysicalCursorPos"));
    assert(getPhysicalCursor && setPhysicalCursor);
    const auto toPhysical=reinterpret_cast<BOOL (WINAPI*)(HWND,LPPOINT)>(
        GetProcAddress(GetModuleHandleA("user32.dll"),"LogicalToPhysicalPointForPerMonitorDPI"));
    assert(toPhysical);
    const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(45);
    while(!window.hasFocus() && !window.shouldClose() && std::chrono::steady_clock::now()<deadline) {
        window.pollEvents();std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    if(!window.hasFocus()) {std::cerr<<"Capture check requires the test window to be focused\n";return 2;}
    RECT original{},confined{},client{};
    assert(GetClipCursor(&original));
    POINT first{},last{};
    auto readClientBounds = [&] {
        assert(GetClientRect(hwnd, &client));
        first = {client.left, client.top};
        last = {client.right, client.bottom};
        assert(ClientToScreen(hwnd, &first) && ClientToScreen(hwnd, &last));
        assert(toPhysical(hwnd, &first) && toPhysical(hwnd, &last));
    };
    auto capture=[&](const char* phase) {
        readClientBounds();
        POINT cursor{};
        assert(getPhysicalCursor(&cursor));
        const RECT interior{first.x + 1, first.y + 1, last.x - 1, last.y - 1};
        if (!PtInRect(&interior, cursor)) {
            if (!setPhysicalCursor((first.x + last.x) / 2, (first.y + last.y) / 2)) {
                const DWORD error = GetLastError();
                std::cerr << phase << ": desktop refused SetPhysicalCursorPos, Win32 error=" << error << '\n';
                return error == ERROR_ACCESS_DENIED ? 2 : 1;
            }
        }
        return captureForCheck(window, phase);
    };
    if(int result=capture("Initial")) return result;
    assert(GetClipCursor(&confined));
    assert(confined.left==first.x+1 && confined.top==first.y+1 && confined.right==last.x-1 && confined.bottom==last.y-1);
    POINT saved{};assert(getPhysicalCursor(&saved));
    for(POINT target : {POINT{first.x-100,first.y-100},POINT{last.x+100,last.y+100}}) {
        assert(setPhysicalCursor(target.x,target.y));
        POINT actual{};assert(getPhysicalCursor(&actual));
        if(actual.x<first.x || actual.y<first.y || actual.x>=last.x || actual.y>=last.y)
            std::cerr<<"Physical cursor "<<actual.x<<","<<actual.y<<" outside "<<first.x<<","<<first.y<<".."<<last.x<<","<<last.y<<"; focused="<<window.hasFocus()<<"\n";
        assert(actual.x>=first.x && actual.y>=first.y && actual.x<last.x && actual.y<last.y);
    }
    assert(setPhysicalCursor(saved.x,saved.y));
    assert(window.captureMouse(false));
    assert(setPhysicalCursor(first.x, first.y));
    POINT outside{};
    assert(getPhysicalCursor(&outside) && !PtInRect(&confined, outside));
    assert(!window.captureMouse(true));
    assert(GetLastError() == ERROR_NOT_READY && !window.isMouseCaptured());
    POINT after{};
    RECT unchanged{};
    assert(getPhysicalCursor(&after) && after.x == outside.x && after.y == outside.y);
    assert(GetClipCursor(&unchanged) && EqualRect(&unchanged, &original));
    assert(setPhysicalCursor((first.x + last.x) / 2, (first.y + last.y) / 2));
    if (int result = capture("Inside-window capture")) return result;
    UINT count=0;
    assert(GetRegisteredRawInputDevices(nullptr,&count,sizeof(RAWINPUTDEVICE))==0 && count>0);
    std::vector<RAWINPUTDEVICE> registered(count);
    assert(GetRegisteredRawInputDevices(registered.data(),&count,sizeof(RAWINPUTDEVICE))!=static_cast<UINT>(-1));
    bool found=false;
    for(const auto& device:registered) found|=device.usUsagePage==1 && device.usUsage==2 && device.hwndTarget==hwnd;
    assert(found);
    RECT bounds{};assert(GetWindowRect(hwnd,&bounds));
    for(UINT flags : {SWP_NOSIZE,SWP_NOMOVE}) {
        Input::clearMouseDelta();
        Input::updateMouseDelta(13, -7);
        assert(SetWindowPos(hwnd,nullptr,bounds.left+12,bounds.top+12,600,340,flags|SWP_NOZORDER|SWP_NOACTIVATE));
        assert(window.isMouseCaptured() && !window.consumeFocusLoss());
        assert(Input::getMouseDeltaX() == 13 && Input::getMouseDeltaY() == -7);
        assert(GetClipCursor(&confined));
        readClientBounds();
        assert(confined.left==first.x+1 && confined.top==first.y+1 && confined.right==last.x-1 && confined.bottom==last.y-1);
    }
    RECT released{};
    for (UINT interruption : {WM_KILLFOCUS, WM_CANCELMODE, WM_ENTERSIZEMOVE}) {
        Input::updateMouseDelta(100, -30);
        SendMessageA(hwnd, interruption, 0, 0);
        assert(window.consumeFocusLoss() && !window.isMouseCaptured());
        assert(GetClipCursor(&released) && EqualRect(&original, &released));
        assert(Input::getMouseDeltaX() == 0 && Input::getMouseDeltaY() == 0);
        if (interruption == WM_ENTERSIZEMOVE) {
            assert(!window.captureMouse(true) && GetLastError() == ERROR_NOT_READY);
            SendMessageA(hwnd, WM_EXITSIZEMOVE, 0, 0);
            assert(window.consumeFocusLoss());
        }
        if (int result = capture("Resume")) return result;
        assert(window.isMouseCaptured());
    }
    for(int cycle=0;cycle<10;++cycle) {
        Input::updateKey('W',true);Input::updateMouseButton(0,true);
        Input::updateMouseDelta(70,-20);
        RECT replacement{};
        if (cycle == 0) {
            POINT cursor{};
            assert(getPhysicalCursor(&cursor));
            replacement = {cursor.x - 3, cursor.y - 3, cursor.x + 4, cursor.y + 4};
            assert(ClipCursor(&replacement));
        } else {
            assert(ClipCursor(nullptr));
        }
        assert(!window.isMouseCaptured());
        window.pollEvents();
        assert(window.consumeFocusLoss() && !window.isMouseCaptured());
        assert(!Input::isKeyDown(KeyCode::W) && !Input::isMouseButtonDown(MouseButton::Left));
        assert(Input::getMouseDeltaX()==0 && Input::getMouseDeltaY()==0);
        if (cycle == 0) {
            assert(GetClipCursor(&unchanged) && EqualRect(&unchanged, &replacement));
            assert(ClipCursor(nullptr));
        }
        if(int result=capture("Confinement recovery")) return result;
        assert(window.isMouseCaptured());
    }
    if(soak) {
        const auto soakStart=std::chrono::steady_clock::now();
        int frames=0;
        while(std::chrono::steady_clock::now()-soakStart<std::chrono::seconds(60)) {
            window.pollEvents();
            if(!window.hasFocus()) {std::cerr<<"Control soak interrupted by focus loss\n";return 2;}
            assert(window.isMouseCaptured());
            SendMessageA(hwnd,WM_KEYDOWN,'W',0);
            assert(Input::isKeyDown(KeyCode::W));
            SendMessageA(hwnd,WM_KEYUP,'W',0);
            assert(!Input::isKeyDown(KeyCode::W));
            for(POINT target : {POINT{first.x-100,first.y-100},POINT{last.x+100,last.y+100}}) {
                assert(setPhysicalCursor(target.x,target.y));
                POINT actual{};assert(getPhysicalCursor(&actual));
                assert(actual.x>=first.x && actual.y>=first.y && actual.x<last.x && actual.y<last.y);
            }
            window.clear();window.swapBuffers();
            std::this_thread::sleep_for(std::chrono::milliseconds(16));
            ++frames;
        }
        std::cout<<"PASS: 60-second continuous capture/input soak; frames="<<frames<<"\n";
    }
    Input::updateKey('W',true);Input::updateMouseDelta(50,20);
    ShowWindow(hwnd,SW_MINIMIZE);window.pollEvents();
    assert(window.isMinimized() && !window.isMouseCaptured() && window.consumeFocusLoss());
    assert(!Input::isKeyDown(KeyCode::W) && Input::getMouseDeltaX()==0);
    assert(GetClipCursor(&released) && EqualRect(&original,&released));
    ShowWindow(hwnd,SW_RESTORE);window.pollEvents();
    assert(!window.isMinimized());
    const auto resumeDeadline=std::chrono::steady_clock::now()+std::chrono::seconds(45);
    while(!window.hasFocus() && std::chrono::steady_clock::now()<resumeDeadline) {
        window.pollEvents();std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    if(int result=capture("Minimize/restore recovery")) return result;
    assert(window.isMouseCaptured());
    window.shutdown();
    assert(GetClipCursor(&released) && EqualRect(&original,&released));
    std::cout<<"PASS: capture rejects an outside pointer without moving it, raw mouse registration, move/resize confinement, focus loss, minimize/restore, and shutdown release\n";
}
