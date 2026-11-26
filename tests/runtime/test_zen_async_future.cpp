#define main zenith_future_example_main
#include "../../build/async_future_completion.cpp"
#undef main
#include <cassert>

int main() {
    using namespace zenith;
    FutureSDKScene scene;
    SceneGame host(scene);host.init();
    stdlib::NonBlockingFutureScope frame;
    const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(3);
    while(scene.successes==0 && std::chrono::steady_clock::now()<deadline) {host.tasks.poll();std::this_thread::yield();}
    assert(scene.successes==1 && scene.result=="SDK future complete");
    stdlib::Promise<std::string> producer;
    auto future=producer.get_future();
    scene.awaitFuture(future,"onResult","onError",-1);
    for(int i=0;i<100;++i) {host.update(0.016f);host.tasks.poll();}
    assert(scene.successes==1);
    producer.set_value("later");host.tasks.poll();
    assert(scene.successes==2 && scene.result=="later");
    stdlib::Promise<std::string> cancelled;
    auto cancelledResult=cancelled.get_future();
    const int id=scene.awaitFuture(cancelledResult,"onResult","onError",-1);
    assert(scene.cancelAsyncTask(id));host.tasks.poll();
    assert(scene.failures==1 && scene.error=="Task cancelled");
    cancelled.set_value("producer still works");assert(cancelledResult.get()=="producer still works");
    stdlib::Promise<std::string> timed;
    scene.awaitFuture(timed.get_future(),"onResult","onError",0);host.tasks.poll();
    assert(scene.failures==2 && scene.error=="Task deadline exceeded");
    stdlib::Promise<std::string> broken;
    auto brokenResult=broken.get_future();
    broken=stdlib::Promise<std::string>();
    scene.awaitFuture(brokenResult,"onResult","onError",-1);host.tasks.poll();
    assert(scene.failures==3);
    bool invalidRejected=false;
    try {scene.awaitFuture({ },"onResult","onError",-1);} catch(const std::future_error&) {invalidRejected=true;}
    assert(invalidRejected);
    stdlib::Promise<std::string> stopped;
    auto stoppedResult=stopped.get_future();
    scene.awaitFuture(stoppedResult,"onResult","onError",-1);
    host.shutdown();stopped.set_value("no callback");host.tasks.poll();
    assert(scene.successes==2 && scene.failures==3 && stoppedResult.get()=="no callback");
    std::cout<<"PASS: Zenith nonblocking future callbacks, frame progress, cancellation, timeout, abandoned/invalid futures and shutdown detachment\n";
}
