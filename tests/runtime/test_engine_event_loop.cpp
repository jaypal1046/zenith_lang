#include "zenith/game/zenith_game.h"
#include <atomic>
#include <cassert>

struct EventLoopProbe:zenith::Game {
    HWND hwnd=nullptr;
    HWND otherWindow=nullptr;
    int stage=0,stops=0,lost=0,gained=0,expectedLost=0,expectedGained=0;
    bool skipFirstUpdate=false;
    std::atomic<bool> finished{false},timedOut{false};
    std::thread watchdog;

    void init() override {
        hwnd=WindowFromDC(wglGetCurrentDC());
        SetWindowTextA(hwnd,"Zenith / Event Loop Check");
        otherWindow=CreateWindowExA(0, "STATIC", "Zenith / Focus Switch Target",
            WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 260, 120,
            nullptr, nullptr, GetModuleHandleA(nullptr), nullptr);
        assert(otherWindow);
        watchdog=std::thread([this]() {
            const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(45);
            while(!finished && std::chrono::steady_clock::now()<deadline) std::this_thread::sleep_for(std::chrono::milliseconds(10));
            if(!finished) {timedOut=true;PostMessageA(hwnd,WM_CLOSE,0,0);}
        });
    }
    void onFocusChanged(bool focused) override {
        if(!focused) {
            ++lost;
            if(stage==4) {
                assert(GetForegroundWindow()==otherWindow);
                assert(!zenith::Input::isKeyDown(zenith::KeyCode::W) && zenith::getMouseDeltaX()==0);
                stage=5;
                assert(SetForegroundWindow(hwnd));
            }
            return;
        }
        ++gained;
        if(stage==0) {
            PostMessageA(hwnd,WM_KEYDOWN,'W',0);
            PostMessageA(hwnd,WM_KEYDOWN,VK_SPACE,0);PostMessageA(hwnd,WM_KEYUP,VK_SPACE,0);
            PostMessageA(hwnd,WM_MOUSEMOVE,0,MAKELPARAM(80,100));
            PostMessageA(hwnd,WM_MOUSEWHEEL,MAKEWPARAM(0,120),0);
            stage=1;skipFirstUpdate=true;
        }
    }
    void update(float dt) override {
        using namespace zenith;
        assert(std::isfinite(dt) && dt>=0 && dt<=0.1f);
        if(skipFirstUpdate) {skipFirstUpdate=false;assert(dt==0);return;}
        if(stage==1) {
            assert(isKeyPressed("w") && wasKeyPressed("w") && Input::isKeyDown(KeyCode::W));
            assert(wasKeyPressed("Space") && wasKeyReleased("Space") && !isKeyPressed("Space"));
            assert(getMouseX()==10 && getMouseY()==5 && getMouseWheel()==1);
            PostMessageA(hwnd,WM_KEYDOWN,'W',0);PostMessageA(hwnd,WM_KEYDOWN,'W',0);
            stage=2;
        } else if(stage==2) {
            assert(isKeyPressed("w") && !wasKeyPressed("w") && getMouseWheel()==0);
            expectedLost=lost+1;expectedGained=gained+1;
            Input::updateMouseDelta(20,10);SendMessageA(hwnd,WM_KILLFOCUS,0,0);
            assert(!Input::isKeyDown(KeyCode::W) && getMouseDeltaX()==0);
            stage=3;
        } else if(stage==3) {
            assert(lost==expectedLost && gained==expectedGained && dt==0);
            assert(!isKeyPressed("w") && !wasKeyPressed("w") && !wasKeyReleased("w"));
            stage=4;
            Input::updateKey('W',true);
            Input::updateMouseDelta(30,-10);
            ShowWindow(otherWindow,SW_SHOWNOACTIVATE);
            assert(SetForegroundWindow(otherWindow));
        } else if(stage==5) {
            assert(GetForegroundWindow()==hwnd && dt==0);
            assert(lost==expectedLost+1 && gained==expectedGained+1);
            assert(!isKeyPressed("w") && getMouseDeltaX()==0 && getMouseDeltaY()==0);
            stage=6;requestGameExit();
        }
    }
    void draw(zenith::Canvas& canvas) override {
        assert(stage!=6);
        canvas.clear("navy");canvas.drawText("Focus this window to check native event delivery.",2,2,"white");
    }
    void shutdown() override {
        ++stops;
        finished=true;
        if(watchdog.joinable()) watchdog.join();
        if(otherWindow) DestroyWindow(otherWindow);
    }
};

int main(int argc,char** argv) {
    using namespace zenith;
    const bool asyncOnly=argc>1 && std::string(argv[1])=="--async";
    const bool reopenOnly=argc>1 && std::string(argv[1])=="--reopen";
    if(!asyncOnly) {
    if(!reopenOnly) {
    EventLoopProbe probe;runGameLoop(probe);
    if(probe.timedOut) {
        std::cerr<<"Event-loop input check requires the test window to remain focused: stage="<<probe.stage
                 <<", gained="<<probe.gained<<", lost="<<probe.lost<<"\n";
        return 2;
    }
    assert(probe.stage==6 && probe.stops==1 && !probe.timedOut);
    assert(activeGameWindow==nullptr && wglGetCurrentContext()==nullptr && !Input::isKeyDown(KeyCode::W));
    }
    struct ExitOnInit:Game {
        int stops=0;
        void init() override {requestGameExit();}
        void update(float) override {assert(false);}
        void draw(Canvas&) override {assert(false);}
        void shutdown() override {++stops;}
    } reopened;
    runGameLoop(reopened);assert(reopened.stops==1 && wglGetCurrentContext()==nullptr);
    MSG queued{};
    while(PeekMessageA(&queued,nullptr,0,0,PM_REMOVE)) {
        assert(queued.message!=WM_QUIT);
        TranslateMessage(&queued);DispatchMessageA(&queued);
    }
    }
    struct AsyncGame:Game {
        std::thread::id owner=std::this_thread::get_id();
        bool completed=false,stopped=false;
        std::atomic<bool> backgroundStarted=false,backgroundStopped=false;
        void init() override {
            tasks.submit([this](TaskControl token) {
                backgroundStarted=true;
                while(!token.stopRequested()) std::this_thread::yield();
                backgroundStopped=true;
            }, [] {assert(false);}, [](std::exception_ptr) {assert(false);});
            tasks.submit([this] {while(!backgroundStarted) std::this_thread::yield();return 12;},[this](int result) {
                assert(std::this_thread::get_id()==owner && result==12);
                completed=true;requestGameExit();
            },[](std::exception_ptr) {assert(false);});
        }
        void shutdown() override {assert(backgroundStopped);stopped=true;}
    } asyncGame;
    runGameLoop(asyncGame);assert(asyncGame.completed && asyncGame.stopped);
    struct PendingAwaitGame:Game {
        stdlib::Promise<int> producer;
        int stops=0;
        void init() override { (void)await_val(producer.get_future()); }
        void shutdown() override { ++stops; }
    } pendingAwait;
    bool rejectedWait=false;
    try {runGameLoop(pendingAwait);}
    catch(const std::logic_error& error) {
        rejectedWait=std::string(error.what()).find("would block the engine thread")!=std::string::npos;
    }
    assert(rejectedWait && pendingAwait.stops==1 && !activeGameWindow && !wglGetCurrentContext());
    struct QuitGame:Game {
        int stops=0;
        void update(float) override {assert(false);}
        void draw(Canvas&) override {assert(false);}
        void shutdown() override {++stops;}
    } quitGame;
    PostQuitMessage(0);runGameLoop(quitGame);
    assert(quitGame.stops==1 && !activeGameWindow && !wglGetCurrentContext());
    struct Failure:Game {
        int stops=0;
        void init() override {throw std::runtime_error("original event error");}
        void shutdown() override {++stops;throw std::runtime_error("secondary shutdown error");}
    } failure;
    bool originalPreserved=false;
    try {runGameLoop(failure);} catch(const std::runtime_error& e) {originalPreserved=std::string(e.what())=="original event error";}
    assert(originalPreserved && failure.stops==1 && !activeGameWindow && !wglGetCurrentContext());
    if(asyncOnly) std::cout<<"PASS: native engine-thread async completion, shutdown and exception cleanup\n";
    else if(reopenOnly) std::cout<<"PASS: window-local shutdown, reopen, async completion, genuine thread quit and exception cleanup\n";
    else std::cout<<"PASS: queued native input, quick taps, repeat edges, mouse coordinates/wheel, focus-loss reset and resume timing, no frame after close, reopen, exception/shutdown cleanup\n";
}
