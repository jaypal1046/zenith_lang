#define main zenith_async_scene_example_main
#include "../../build/async_scene_tasks.cpp"
#undef main
#include <cassert>

struct CheckedScene : AsyncSDKScene {
    std::thread::id owner=std::this_thread::get_id();
    int stops=0;
    void onShutdown() override {++stops;}
    void triggerCallback(std::string name,std::string value="") override {
        assert(std::this_thread::get_id()==owner);
        AsyncSDKScene::triggerCallback(std::move(name),std::move(value));
    }
};

int main() {
    using namespace zenith;
    CheckedScene scene;
    bool rejected=false;
    try {scene.startAsyncTask([](std::string v){return v;},"", "onResult", "onError", -1);} catch(const std::logic_error&) {rejected=true;}
    assert(rejected);
    SceneGame host(scene);host.init();
    {
        SceneGame other(scene);rejected=false;
        try {other.init();} catch(const std::logic_error&) {rejected=true;}
        assert(rejected);other.shutdown();
    }
    assert(scene.stops==0);
    auto until=[&](auto condition) {
        const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(3);
        while(!condition() && std::chrono::steady_clock::now()<deadline) {host.tasks.poll();std::this_thread::yield();}
        assert(condition());
    };
    until([&]{return scene.successes==1;});
    assert(scene.result=="SDK task complete" && !scene.cancelAsyncTask(scene.taskId));
    int id=scene.startAsyncTask([](std::string v){return v;},"unused","onResult","onError",-1);
    assert(scene.cancelAsyncTask(id));host.tasks.poll();
    assert(scene.failures==1 && scene.error=="Task cancelled" && !scene.cancelAsyncTask(id));
    scene.startAsyncTask([](std::string v){return v;},"unused","onResult","onError",0);
    host.tasks.poll();assert(scene.failures==2 && scene.error=="Task deadline exceeded");
    scene.startAsyncTask([](std::string)->std::string {throw std::runtime_error("worker error");},"","onResult","onError",-1);
    until([&]{return scene.failures==3;});assert(scene.error=="worker error");
    for(const std::string& callback:{"missing","onFrame"}) {
        rejected=false;
        try {scene.startAsyncTask([](std::string v){return v;},"",callback,"onError",-1);} catch(const std::invalid_argument&) {rejected=true;}
        assert(rejected);
    }
    rejected=false;
    try {scene.startAsyncTask([](std::string v){return v;},"","onResult","onError",-2);} catch(const std::invalid_argument&) {rejected=true;}
    assert(rejected);
    int successes=scene.successes;
    scene.startAsyncTask([](std::string v){return v;},"late","onResult","onError",-1);
    host.shutdown();host.tasks.poll();assert(scene.successes==successes);
    assert(scene.stops==1);
    assert(!scene.cancelAsyncTask(id));
    rejected=false;
    try {scene.startAsyncTask([](std::string v){return v;},"","onResult","onError",-1);} catch(const std::logic_error&) {rejected=true;}
    assert(rejected);
    host.init();
    scene.startAsyncTask([](std::string v){return v;},"restarted","onResult","onError",-1);
    until([&]{return scene.successes==successes+1;});assert(scene.result=="restarted");
    host.shutdown();assert(scene.stops==2);
    CheckedScene automatic;
    { SceneGame scoped(automatic);scoped.init(); }
    assert(automatic.stops==1);
    rejected=false;
    try {automatic.startAsyncTask([](std::string v){return v;},"","onResult","onError",-1);}
    catch(const std::logic_error&) {rejected=true;}
    assert(rejected);
    struct FailedLoad:game::Scene {
        int stops=0;
        void onLoad() override {throw std::runtime_error("load failed");}
        void onShutdown() override {++stops;}
    } failedLoad;
    {
        SceneGame scoped(failedLoad);
        bool loadFailed=false;
        try {scoped.init();} catch(const std::runtime_error&) {loadFailed=true;}
        assert(loadFailed);
    }
    assert(failedLoad.stops==1);
    struct FailedCleanup:game::Scene {
        int stops=0;
        void onShutdown() override {++stops;throw std::runtime_error("expected cleanup failure");}
    } failedCleanup;
    bool originalPreserved=false;
    try {
        SceneGame scoped(failedCleanup);scoped.init();
        throw std::runtime_error("original scene failure");
    } catch(const std::runtime_error& error) {originalPreserved=std::string(error.what())=="original scene failure";}
    assert(originalPreserved && failedCleanup.stops==1);
    std::cout<<"PASS: Zenith-owned scene task, owner-thread callbacks, cancellation, deadlines, errors, validation and shutdown\n";
}
