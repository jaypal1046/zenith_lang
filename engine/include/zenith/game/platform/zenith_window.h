#ifndef ZENITH_WINDOW_H
#define ZENITH_WINDOW_H
#include <algorithm>

#include "zenith/common/zenith_common.h"
#include <string>
#include <vector>
#include <functional>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <unordered_map>
#include <cmath>
#include <mutex>

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <GL/gl.h>
#pragma comment(lib, "opengl32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "user32.lib")
#endif

namespace zenith {

enum class KeyCode {
    Unknown = 0,
    Space = 32,
    A = 'A', B = 'B', C = 'C', D = 'D', E = 'E', F = 'F', G = 'G', H = 'H',
    I = 'I', J = 'J', K = 'K', L = 'L', M = 'M', N = 'N', O = 'O', P = 'P',
    Q = 'Q', R = 'R', S = 'S', T = 'T', U = 'U', V = 'V', W = 'W', X = 'X',
    Y = 'Y', Z = 'Z',
    Escape = 27,
    Enter = 13,
    Up = 38, Down = 40, Left = 37, Right = 39
};

enum class MouseButton {
    Left = 0,
    Right = 1,
    Middle = 2
};

struct WindowConfig {
    std::string title = "Zenith Game Engine";
    int width = 1280;
    int height = 720;
    bool vsync = true;
    bool resizable = true;
    bool fullscreen = false;
    float targetFps = 60.0f;
};

struct Color {
    float r = 1.0f;
    float g = 1.0f;
    float b = 1.0f;
    float a = 1.0f;

    static Color White() { return {1.0f, 1.0f, 1.0f, 1.0f}; }
    static Color Black() { return {0.0f, 0.0f, 0.0f, 1.0f}; }
    static Color Red() { return {1.0f, 0.0f, 0.0f, 1.0f}; }
    static Color Green() { return {0.0f, 1.0f, 0.0f, 1.0f}; }
    static Color Blue() { return {0.0f, 0.0f, 1.0f, 1.0f}; }
    static Color Yellow() { return {1.0f, 1.0f, 0.0f, 1.0f}; }
    static Color Cyan() { return {0.0f, 1.0f, 1.0f, 1.0f}; }
    static Color Magenta() { return {1.0f, 0.0f, 1.0f, 1.0f}; }
    static Color Clear() { return {0.0f, 0.0f, 0.0f, 0.0f}; }
};

struct Camera2D {
    float positionX = 0.0f;
    float positionY = 0.0f;
    float zoom = 1.0f;
    float rotation = 0.0f;
};

class Input {
private:
    static inline std::unordered_map<int, bool> s_keysDown;
    static inline std::unordered_map<int, bool> s_keysPressed;
    static inline std::unordered_map<int, bool> s_keysReleased;
    static inline std::mutex s_mutex;
    static inline float s_mouseX = 0.0f;
    static inline float s_mouseY = 0.0f;
    static inline float s_mouseWheel = 0.0f;
    static inline float s_mouseDeltaX = 0.0f, s_mouseDeltaY = 0.0f;

public:
    static void updateKey(int key, bool pressed) {
        std::lock_guard<std::mutex> lock(s_mutex);
        if(s_keysDown[key]==pressed) return;
        if(pressed) s_keysPressed[key]=true;
        else s_keysReleased[key]=true;
        s_keysDown[key] = pressed;
    }

    static void updateMousePosition(float x, float y) {
        std::lock_guard<std::mutex> lock(s_mutex);
        s_mouseX = x;
        s_mouseY = y;
    }

    static void updateMouseButton(int button, bool pressed) {
        if (button >= 0 && button < 3) {
            constexpr int keys[]={1,2,4};updateKey(keys[button],pressed);
        }
    }

    static void endFrame() {
        std::lock_guard<std::mutex> lock(s_mutex);
        s_keysPressed.clear();
        s_keysReleased.clear();
        s_mouseWheel = 0;
        s_mouseDeltaX = s_mouseDeltaY = 0;
    }

    static void reset() {
        std::lock_guard<std::mutex> lock(s_mutex);
        s_keysDown.clear();
        s_keysPressed.clear();
        s_keysReleased.clear();
        s_mouseWheel = 0;
        s_mouseDeltaX = s_mouseDeltaY = 0;
    }

    static bool isKeyDown(KeyCode key) {
        std::lock_guard<std::mutex> lock(s_mutex);
        return s_keysDown[static_cast<int>(key)];
    }

    static bool isKeyPressed(KeyCode key) {
        std::lock_guard<std::mutex> lock(s_mutex);
        return s_keysPressed[static_cast<int>(key)];
    }

    static bool wasKeyReleased(KeyCode key) {std::lock_guard<std::mutex> lock(s_mutex);return s_keysReleased[static_cast<int>(key)];}
    static float getAxis(KeyCode negative,KeyCode positive) {std::lock_guard<std::mutex> lock(s_mutex);return static_cast<float>(positive!=KeyCode::Unknown && s_keysDown[static_cast<int>(positive)])-static_cast<float>(negative!=KeyCode::Unknown && s_keysDown[static_cast<int>(negative)]);}
    static float getMouseX() { std::lock_guard<std::mutex> lock(s_mutex);return s_mouseX; }
    static float getMouseY() { std::lock_guard<std::mutex> lock(s_mutex);return s_mouseY; }
    static void updateMouseWheel(float steps) { std::lock_guard<std::mutex> lock(s_mutex);s_mouseWheel += steps; }
    static float getMouseWheel() { std::lock_guard<std::mutex> lock(s_mutex);return s_mouseWheel; }
    static void updateMouseDelta(float x,float y) { std::lock_guard<std::mutex> lock(s_mutex);s_mouseDeltaX += x; s_mouseDeltaY += y; }
    static float getMouseDeltaX() { std::lock_guard<std::mutex> lock(s_mutex);return s_mouseDeltaX; }
    static float getMouseDeltaY() { std::lock_guard<std::mutex> lock(s_mutex);return s_mouseDeltaY; }
    static void clearMouseDelta() { std::lock_guard<std::mutex> lock(s_mutex);s_mouseDeltaX=s_mouseDeltaY=0; }
    static bool isMouseButtonDown(MouseButton button) {
        int idx = static_cast<int>(button);
        constexpr int keys[]={1,2,4};return idx>=0 && idx<3 && isKeyDown(static_cast<KeyCode>(keys[idx]));
    }
};

struct ActionBinding {
    KeyCode key = KeyCode::Unknown;
    MouseButton mouseButton = static_cast<MouseButton>(-1);
};

class InputMap {
public:
    static InputMap& instance() {
        static InputMap map;
        return map;
    }

    void bindKey(const std::string& actionName, KeyCode key) {
        m_bindings[actionName].key = key;
    }

    void bindMouseButton(const std::string& actionName, MouseButton button) {
        m_bindings[actionName].mouseButton = button;
    }

    bool isActionDown(const std::string& actionName) const {
        auto it = m_bindings.find(actionName);
        if (it == m_bindings.end()) return false;
        if (it->second.key != KeyCode::Unknown) {
            return Input::isKeyDown(it->second.key);
        }
        if (static_cast<int>(it->second.mouseButton) >= 0) {
            return Input::isMouseButtonDown(it->second.mouseButton);
        }
        return false;
    }

    bool isActionPressed(const std::string& actionName) const {
        auto it = m_bindings.find(actionName);
        if (it == m_bindings.end()) return false;
        if (it->second.key != KeyCode::Unknown) {
            return Input::isKeyPressed(it->second.key);
        }
        return false;
    }

private:
    std::unordered_map<std::string, ActionBinding> m_bindings;
};

class CameraShake {
public:
    float intensity = 0.0f;
    float duration = 0.0f;
    float timer = 0.0f;
    float offsetX = 0.0f;
    float offsetY = 0.0f;

    void shake(float pIntensity, float pDuration) {
        intensity = pIntensity;
        duration = pDuration;
        timer = pDuration;
    }

    void update(float dt) {
        if (timer > 0.0f) {
            timer -= dt;
            float progress = timer / duration;
            float currentIntensity = intensity * progress;
            offsetX = ((float)(rand() % 2000 - 1000) / 1000.0f) * currentIntensity;
            offsetY = ((float)(rand() % 2000 - 1000) / 1000.0f) * currentIntensity;
        } else {
            offsetX = 0.0f;
            offsetY = 0.0f;
        }
    }
};

class TweenEngine {
public:
    static float easeLinear(float t) { return t; }
    static float easeInQuad(float t) { return t * t; }
    static float easeOutQuad(float t) { return t * (2.0f - t); }
    static float easeInOutQuad(float t) { return t < 0.5f ? 2.0f * t * t : -1.0f + (4.0f - 2.0f * t) * t; }

    static float interpolate(float start, float end, float progress, const std::string& ease = "linear") {
        float t = std::clamp(progress, 0.0f, 1.0f);
        float e = t;
        if (ease == "in") e = easeInQuad(t);
        else if (ease == "out") e = easeOutQuad(t);
        else if (ease == "in_out") e = easeInOutQuad(t);
        return start + (end - start) * e;
    }
};

class InputInjector {
public:
    static void injectKeyPress(KeyCode key) {
        Input::updateKey(static_cast<int>(key), true);
    }
    static void injectKeyRelease(KeyCode key) {
        Input::updateKey(static_cast<int>(key), false);
    }
    static void injectMouseMove(float x, float y) {
        Input::updateMousePosition(x, y);
    }
    static void injectMouseButton(MouseButton button, bool pressed) {
        Input::updateMouseButton(static_cast<int>(button), pressed);
    }
};

class HeadlessRunner {
public:
    static void runDeterministic(std::function<void(float fixedDt)> stepFunc, int frameCount = 60, float fixedStep = 1.0f / 60.0f) {
        for (int frame = 0; frame < frameCount; ++frame) {
            stepFunc(fixedStep);
            Input::endFrame();
        }
    }
};

class NativeWindow {
private:
    WindowConfig m_config;
    bool m_shouldClose = false;
    bool m_focusLost = false;
    double m_deltaTime = 0.0;
    std::chrono::steady_clock::time_point m_lastFrameTime;
    
#ifdef _WIN32
    HWND m_hwnd = nullptr;
    HWND m_studioParent = nullptr;
    DWORD m_studioThread = 0;
    HDC m_hdc = nullptr;
    HGLRC m_hglrc = nullptr;
    bool m_mouseCaptured = false;
    bool m_sizing = false;
    bool m_frameTimeInterrupted = false;
    bool m_studioControlled = false;
    bool m_studioPaused = false;
    bool m_studioStep = false;
    RECT m_mouseClip{};

    void focusStudioViewport() {
        if (!m_studioParent) return;
        const HWND workspace = GetAncestor(m_studioParent, GA_ROOT);
        if (workspace && GetForegroundWindow() != workspace) SetForegroundWindow(workspace);
        SetFocus(m_hwnd);
    }

    bool mouseClipRect(RECT& rect) const {
        if(!GetClientRect(m_hwnd,&rect)) return false;
        POINT first{rect.left,rect.top},last{rect.right,rect.bottom};
        if(!ClientToScreen(m_hwnd,&first) || !ClientToScreen(m_hwnd,&last)) return false;
        // Cursor confinement uses physical pixels even for DPI-virtualized windows.
        static const auto toPhysical=reinterpret_cast<BOOL (WINAPI*)(HWND,LPPOINT)>(
            GetProcAddress(GetModuleHandleA("user32.dll"),"LogicalToPhysicalPointForPerMonitorDPI"));
        if(!toPhysical) {SetLastError(ERROR_CALL_NOT_IMPLEMENTED);return false;}
        if(!toPhysical(m_hwnd,&first) || !toPhysical(m_hwnd,&last)) return false;
        // Fractional display scaling can round a clipped cursor onto the outside edge.
        rect={first.x+1,first.y+1,last.x-1,last.y-1};
        return true;
    }

    void interruptInput() {
        m_focusLost = true;
        m_frameTimeInterrupted = true;
        captureMouse(false);
        Input::reset();
    }

    bool acceptsInput() const {
        return !m_sizing && !m_studioPaused;
    }

    bool ownsMouseClip() const {
        RECT current{};
        return GetClipCursor(&current) && EqualRect(&current, &m_mouseClip);
    }

    void releaseMouseClip() {
        if (ownsMouseClip()) ClipCursor(nullptr);
        m_mouseClip = {};
    }

    bool confineMouse() {
        RECT rect{};
        if (!mouseClipRect(rect)) return false;
        if (rect.right <= rect.left || rect.bottom <= rect.top) {
            SetLastError(ERROR_INVALID_PARAMETER);
            return false;
        }
        static const auto getPhysicalCursor = reinterpret_cast<BOOL (WINAPI*)(LPPOINT)>(
            GetProcAddress(GetModuleHandleA("user32.dll"), "GetPhysicalCursorPos"));
        if (!getPhysicalCursor) {
            SetLastError(ERROR_CALL_NOT_IMPLEMENTED);
            return false;
        }
        POINT cursor{};
        if (!getPhysicalCursor(&cursor)) return false;
        // ClipCursor would pull an outside pointer into these bounds.
        if (!PtInRect(&rect, cursor)) {
            SetLastError(ERROR_NOT_READY);
            return false;
        }
        if (!ClipCursor(&rect)) return false;
        m_mouseClip = rect;
        return true;
    }
#endif

public:
    NativeWindow() = default;
    ~NativeWindow() { shutdown(); }

    bool initialize(const WindowConfig& config = WindowConfig()) {
        m_shouldClose=false;m_focusLost=false;
        Input::reset();
        m_config = config;
        m_lastFrameTime = std::chrono::steady_clock::now();

#ifdef _WIN32
        HINSTANCE hInstance = GetModuleHandle(NULL);
        WNDCLASSA wc = {};
        wc.style = CS_OWNDC | CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = [](HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) -> LRESULT {
            auto* window = reinterpret_cast<NativeWindow*>(GetWindowLongPtrA(hwnd,GWLP_USERDATA));
            switch (msg) {
                case WM_CLOSE:
                    if(window) {window->m_shouldClose=true;window->captureMouse(false);}
                    return 0;
                case WM_KILLFOCUS:
                case WM_CANCELMODE:
                    if (window) window->interruptInput();
                    break;
                case WM_ACTIVATE:
                    if (window && LOWORD(wParam) == WA_INACTIVE) window->interruptInput();
                    break;
                case WM_ENTERSIZEMOVE:
                case WM_EXITSIZEMOVE:
                    if (window) {
                        window->m_sizing = msg == WM_ENTERSIZEMOVE;
                        window->interruptInput();
                    }
                    break;
                case WM_SIZE:
                    if(wParam==SIZE_MINIMIZED) {
                        if (window) window->interruptInput();
                        break;
                    }
                    [[fallthrough]];
                case WM_MOVE:
                    if (window && window->m_mouseCaptured &&
                        (!window->hasFocus() || !window->ownsMouseClip() || !window->confineMouse())) {
                        window->interruptInput();
                    }
                    break;
                case WM_SETCURSOR:
                    if(window && window->m_mouseCaptured && LOWORD(lParam)==HTCLIENT) {SetCursor(nullptr);return TRUE;}
                    break;
                case WM_INPUT: {
                    if(window && window->m_mouseCaptured && window->acceptsInput() && window->hasFocus()) {
                        RAWINPUT raw{};UINT bytes=sizeof(raw);
                        UINT result=GetRawInputData(reinterpret_cast<HRAWINPUT>(lParam),RID_INPUT,&raw,&bytes,sizeof(RAWINPUTHEADER));
                        if(result!=static_cast<UINT>(-1) && result>=sizeof(RAWINPUTHEADER)+sizeof(RAWMOUSE) && raw.header.dwType==RIM_TYPEMOUSE && !(raw.data.mouse.usFlags&MOUSE_MOVE_ABSOLUTE))
                            Input::updateMouseDelta(static_cast<float>(raw.data.mouse.lLastX),static_cast<float>(raw.data.mouse.lLastY));
                    }
                    break;
                }
                case WM_KEYDOWN:
                case WM_SYSKEYDOWN:
                    if(msg==WM_SYSKEYDOWN && wParam==VK_F4) return DefWindowProcA(hwnd,msg,wParam,lParam);
                    // A held key must not reappear through auto-repeat after a focus reset.
                    if(window && window->acceptsInput() && !(lParam & (1LL<<30)))
                        Input::updateKey(static_cast<int>(wParam), true);
                    if (msg == WM_SYSKEYDOWN) return DefWindowProcA(hwnd, msg, wParam, lParam);
                    break;
                case WM_KEYUP:
                case WM_SYSKEYUP:
                    if(window && window->acceptsInput()) Input::updateKey(static_cast<int>(wParam), false);
                    if (msg == WM_SYSKEYUP) return DefWindowProcA(hwnd, msg, wParam, lParam);
                    break;
                case WM_MOUSEMOVE:
                    if (window && window->acceptsInput())
                        Input::updateMousePosition(static_cast<short>(LOWORD(lParam)), static_cast<short>(HIWORD(lParam)));
                    break;
                case WM_MOUSEWHEEL:
                    if (window && window->acceptsInput()) Input::updateMouseWheel(static_cast<short>(HIWORD(wParam)) / 120.0f);
                    break;
                case WM_LBUTTONDOWN:
                case WM_RBUTTONDOWN:
                case WM_MBUTTONDOWN:
                    if (window) {
                        if (msg != WM_MBUTTONDOWN) window->focusStudioViewport();
                        if (window->acceptsInput()) {
                            Input::updateMousePosition(static_cast<short>(LOWORD(lParam)), static_cast<short>(HIWORD(lParam)));
                            Input::updateMouseButton(msg == WM_LBUTTONDOWN ? 0 : msg == WM_RBUTTONDOWN ? 1 : 2, true);
                        }
                    }
                    break;
                case WM_LBUTTONUP:
                case WM_RBUTTONUP:
                case WM_MBUTTONUP:
                    if (window && window->acceptsInput())
                        Input::updateMouseButton(msg == WM_LBUTTONUP ? 0 : msg == WM_RBUTTONUP ? 1 : 2, false);
                    break;
                case WM_APP + 1:
                    if (window && window->m_studioControlled && window->m_studioPaused != (wParam != 0)) {
                        window->m_studioPaused = wParam != 0;
                        window->m_studioStep = false;
                        window->m_frameTimeInterrupted = true;
                        window->captureMouse(false);
                        Input::reset();
                    }
                    return 0;
                case WM_APP + 2:
                    if (window && window->m_studioControlled && window->m_studioPaused) window->m_studioStep = true;
                    return 0;
                case WM_DESTROY:
                    if(window) {window->m_shouldClose=true;window->captureMouse(false);}
                    return 0;
            }
            return DefWindowProcA(hwnd, msg, wParam, lParam);
        };
        wc.hInstance = hInstance;
        wc.lpszClassName = "ZenithWindowClass";
        wc.hCursor = LoadCursor(NULL, IDC_ARROW);
        wc.hIcon = LoadIconA(hInstance, MAKEINTRESOURCEA(1));

        RegisterClassA(&wc);

        RECT rect = {0, 0, m_config.width, m_config.height};
        m_studioParent = nullptr;
        const auto* studioScene = std::getenv("ZENITH_STUDIO_SCENE");
        m_studioControlled = studioScene && *studioScene;
        m_studioPaused = m_studioStep = false;
        m_sizing = m_frameTimeInterrupted = false;
        if (const char* parent = std::getenv("ZENITH_STUDIO_PARENT")) {
            char* end = nullptr;
            const auto address = std::strtoull(parent, &end, 10);
            m_studioParent = reinterpret_cast<HWND>(static_cast<std::uintptr_t>(address));
            if (*end || !m_studioParent || !GetClientRect(m_studioParent, &rect)) return false;
            m_studioControlled = true;
        } else {
            AdjustWindowRect(&rect, WS_OVERLAPPEDWINDOW, FALSE);
        }
        const DWORD style = m_studioParent ? WS_CHILD | WS_CLIPSIBLINGS : WS_OVERLAPPEDWINDOW;

        m_hwnd = CreateWindowExA(
            0, "ZenithWindowClass", m_config.title.c_str(),
            style | WS_VISIBLE,
            m_studioParent ? 0 : CW_USEDEFAULT, m_studioParent ? 0 : CW_USEDEFAULT,
            std::max<LONG>(1, rect.right - rect.left), std::max<LONG>(1, rect.bottom - rect.top),
            m_studioParent, NULL, hInstance, NULL
        );

        if (!m_hwnd) return false;
        SetWindowLongPtrA(m_hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(this));
        if (m_studioParent) {
            const DWORD parentThread = GetWindowThreadProcessId(m_studioParent, nullptr);
            if (parentThread && parentThread != GetCurrentThreadId() && AttachThreadInput(GetCurrentThreadId(), parentThread, TRUE)) {
                m_studioThread = parentThread;
            }
        }

        m_hdc = GetDC(m_hwnd);

        PIXELFORMATDESCRIPTOR pfd = {};
        pfd.nSize = sizeof(PIXELFORMATDESCRIPTOR);
        pfd.nVersion = 1;
        pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
        pfd.iPixelType = PFD_TYPE_RGBA;
        pfd.cColorBits = 32;
        pfd.cDepthBits = 24;
        pfd.cStencilBits = 8;

        int format = ChoosePixelFormat(m_hdc, &pfd);
        if(!format || !SetPixelFormat(m_hdc,format,&pfd)) {shutdown();return false;}

        m_hglrc = wglCreateContext(m_hdc);
        if(!m_hglrc || !wglMakeCurrent(m_hdc,m_hglrc)) {shutdown();return false;}

        const auto swapAddress=wglGetProcAddress("wglSwapIntervalEXT");
        const auto swapValue=reinterpret_cast<std::intptr_t>(swapAddress);
        if(swapValue>3 || swapValue<-1) {
            const auto setSwapInterval=reinterpret_cast<BOOL (WINAPI*)(int)>(swapAddress);
            setSwapInterval(m_config.vsync ? 1 : 0);
        }

        // Setup OpenGL 2D ortho state
        glViewport(0, 0, m_config.width, m_config.height);
        glMatrixMode(GL_PROJECTION);
        glLoadIdentity();
        glOrtho(0, m_config.width, m_config.height, 0, -1, 1);
        glMatrixMode(GL_MODELVIEW);
        glLoadIdentity();

        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
#endif
        return true;
    }

    void pollEvents() {
        Input::endFrame();
#ifdef _WIN32
        MSG msg;
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
            if (msg.message == WM_QUIT) {
                m_shouldClose = true;
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
            if(m_shouldClose) break;
        }
        if(m_mouseCaptured && !isMouseCaptured()) {
            interruptInput();
        }
        if (m_studioParent) {
            RECT area{};
            if (!GetClientRect(m_studioParent, &area)) requestClose();
            else if (area.right > 0 && area.bottom > 0 && (area.right != getWidth() || area.bottom != getHeight())) {
                MoveWindow(m_hwnd, 0, 0, area.right, area.bottom, TRUE);
            }
        }
#endif
        auto now = std::chrono::steady_clock::now();
        m_deltaTime = std::chrono::duration<double>(now - m_lastFrameTime).count();
#ifdef _WIN32
        if (m_frameTimeInterrupted) {
            m_deltaTime = 0.0;
            m_frameTimeInterrupted = false;
        }
#endif
        m_lastFrameTime = now;
    }

    void clear(const Color& color = Color::Black()) {
#ifdef _WIN32
        glClearColor(color.r, color.g, color.b, color.a);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
#endif
    }

    void swapBuffers() {
#ifdef _WIN32
        SwapBuffers(m_hdc);
#endif
    }

    bool isMouseCaptured() const {
#ifdef _WIN32
        if(!m_mouseCaptured || !hasFocus()) return false;
        RECT client{};
        return mouseClipRect(client) && EqualRect(&client, &m_mouseClip) && ownsMouseClip();
#else
        return false;
#endif
    }

    bool captureMouse(bool capture) {
#ifdef _WIN32
        if(!capture && !m_mouseCaptured) return true;
        if (capture && m_mouseCaptured) {
            if (isMouseCaptured()) return true;
            interruptInput();
            SetLastError(ERROR_NOT_READY);
            return false;
        }
        if(capture) {
            if(!m_hwnd) {SetLastError(ERROR_INVALID_WINDOW_HANDLE);return false;}
            if(!hasFocus() || !acceptsInput()) {SetLastError(ERROR_NOT_READY);return false;}
            if (!confineMouse()) return false;
            RAWINPUTDEVICE device{0x01,0x02,0,m_hwnd};
            if(!RegisterRawInputDevices(&device,1,sizeof(device))) {
                const DWORD error = GetLastError();
                releaseMouseClip();
                SetLastError(error);
                return false;
            }
            m_mouseCaptured=true;SetCursor(nullptr);
        } else {
            m_mouseCaptured = false;
            releaseMouseClip();
            RAWINPUTDEVICE device{0x01,0x02,RIDEV_REMOVE,nullptr};
            RegisterRawInputDevices(&device,1,sizeof(device));
            SetCursor(LoadCursor(nullptr,IDC_ARROW));
        }
        Input::clearMouseDelta();
        return true;
#else
        return !capture;
#endif
    }

    void shutdown() {
#ifdef _WIN32
        captureMouse(false);
        Input::reset();
        if (m_hglrc) {
            wglMakeCurrent(NULL, NULL);
            wglDeleteContext(m_hglrc);
            m_hglrc = nullptr;
        }
        if (m_hdc && m_hwnd) {
            ReleaseDC(m_hwnd, m_hdc);
            m_hdc = nullptr;
        }
        if (m_hwnd) {
            DestroyWindow(m_hwnd);
            m_hwnd = nullptr;
        }
        if (m_studioThread) {
            AttachThreadInput(GetCurrentThreadId(), m_studioThread, FALSE);
            m_studioThread = 0;
        }
#endif
    }

    bool shouldClose() const { return m_shouldClose; }
    bool consumeFocusLoss() {bool lost=m_focusLost;m_focusLost=false;return lost;}
    void requestClose() {m_shouldClose=true;captureMouse(false);}
    void setShouldClose(bool close) { m_shouldClose = close; }
    float getDeltaTime() const { return static_cast<float>(m_deltaTime); }
    bool hasFocus() const {
#ifdef _WIN32
        if (m_studioParent) {
            GUITHREADINFO info{};
            info.cbSize = sizeof(info);
            return GetForegroundWindow() == GetAncestor(m_studioParent, GA_ROOT) &&
                   (GetFocus() == m_hwnd || (GetGUIThreadInfo(0, &info) && info.hwndFocus == m_hwnd));
        }
        return m_hwnd && GetForegroundWindow()==m_hwnd && !IsIconic(m_hwnd);
#else
        return false;
#endif
    }
    bool isMinimized() const {
#ifdef _WIN32
        if (m_studioParent) return !IsWindowVisible(m_hwnd) || IsIconic(GetAncestor(m_studioParent, GA_ROOT));
        return m_hwnd && IsIconic(m_hwnd);
#else
        return false;
#endif
    }
    int getWidth() const {
#ifdef _WIN32
        RECT rect{};if(m_hwnd && GetClientRect(m_hwnd,&rect)) return rect.right-rect.left;
#endif
        return m_config.width;
    }
    int getHeight() const {
#ifdef _WIN32
        RECT rect{};if(m_hwnd && GetClientRect(m_hwnd,&rect)) return rect.bottom-rect.top;
#endif
        return m_config.height;
    }
#ifdef _WIN32
    HWND getHwnd() const {
        return m_hwnd;
    }
    bool isStudioViewport() const { return m_studioParent != nullptr; }
    bool isStudioControlled() const { return m_studioControlled; }
    bool studioPaused() const { return m_studioPaused; }
    bool consumeStudioStep() { const bool step = m_studioStep; m_studioStep = false; return step; }
#endif
};

// Immediate mode 2D Renderer for Code-First Game Development
class Renderer2D {
public:
    static void beginCamera(const Camera2D& camera) {
#ifdef _WIN32
        glPushMatrix();
        glTranslatef(-camera.positionX, -camera.positionY, 0.0f);
        glScalef(camera.zoom, camera.zoom, 1.0f);
        glRotatef(camera.rotation, 0.0f, 0.0f, 1.0f);
#endif
    }

    static void endCamera() {
#ifdef _WIN32
        glPopMatrix();
#endif
    }

    static void drawRect(float x, float y, float width, float height, const Color& color) {
#ifdef _WIN32
        glColor4f(color.r, color.g, color.b, color.a);
        glBegin(GL_QUADS);
            glVertex2f(x, y);
            glVertex2f(x + width, y);
            glVertex2f(x + width, y + height);
            glVertex2f(x, y + height);
        glEnd();
#endif
    }

    static void drawRectOutline(float x, float y, float width, float height, const Color& color, float lineWidth = 1.0f) {
#ifdef _WIN32
        glLineWidth(lineWidth);
        glColor4f(color.r, color.g, color.b, color.a);
        glBegin(GL_LINE_LOOP);
            glVertex2f(x, y);
            glVertex2f(x + width, y);
            glVertex2f(x + width, y + height);
            glVertex2f(x, y + height);
        glEnd();
#endif
    }

    static void drawLine(float x1, float y1, float x2, float y2, const Color& color, float thickness = 1.0f) {
#ifdef _WIN32
        glLineWidth(thickness);
        glColor4f(color.r, color.g, color.b, color.a);
        glBegin(GL_LINES);
            glVertex2f(x1, y1);
            glVertex2f(x2, y2);
        glEnd();
#endif
    }

    static void drawCircle(float cx, float cy, float radius, const Color& color, int segments = 32) {
#ifdef _WIN32
        glColor4f(color.r, color.g, color.b, color.a);
        glBegin(GL_TRIANGLE_FAN);
            glVertex2f(cx, cy);
            for (int i = 0; i <= segments; ++i) {
                float angle = i * 2.0f * 3.14159265f / segments;
                glVertex2f(cx + cosf(angle) * radius, cy + sinf(angle) * radius);
            }
        glEnd();
#endif
    }
};

} // namespace zenith

#endif // ZENITH_WINDOW_H
