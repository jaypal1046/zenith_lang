#include "zenith/game/zenith_async_tasks.h"
#include <cassert>
#include <iostream>

int main() {
    using namespace zenith;
    const auto owner=std::this_thread::get_id();
    AsyncTasks tasks;
    std::promise<void> release;
    auto gate=release.get_future().share();
    bool completed=false,failed=false;
    tasks.submit([gate,owner] {assert(std::this_thread::get_id()!=owner);gate.wait();return 42;},
                 [&](int value) {assert(std::this_thread::get_id()==owner && value==42);completed=true;},
                 [&](std::exception_ptr) {failed=true;});
    tasks.poll();assert(!completed && !failed);
    release.set_value();
    auto finish=[&](auto condition) {
        const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(3);
        while(!condition() && std::chrono::steady_clock::now()<deadline) {tasks.poll();std::this_thread::yield();}
        assert(condition());
    };
    finish([&]{return completed;});
    bool nested=false;
    tasks.submit([] {}, [&] {
        tasks.submit([] {return std::make_unique<int>(7);},
                     [&](std::unique_ptr<int> result) {nested=*result==7;},
                     [](std::exception_ptr) {assert(false);});
    }, [](std::exception_ptr) {assert(false);});
    finish([&]{return nested;});
    tasks.submit([]()->int {throw std::runtime_error("worker failure");},
                 [](int) {assert(false);}, [&](std::exception_ptr error) {
        assert(std::this_thread::get_id()==owner);
        try {std::rethrow_exception(error);} catch(const std::runtime_error& e) {failed=std::string(e.what())=="worker failure";}
    });
    finish([&]{return failed;});
    struct NoDefault {int value;explicit NoDefault(int v):value(v) {}};
    bool nondefault=false;
    tasks.submit([] {return NoDefault(8);}, [&](NoDefault result) {nondefault=result.value==8;}, [](std::exception_ptr) {assert(false);});
    finish([&]{return nondefault;});
    bool wrongThreadRejected=false;
    std::thread wrong([&] {try {tasks.poll();} catch(const std::logic_error&) {wrongThreadRejected=true;}});
    wrong.join();assert(wrongThreadRejected);
    std::atomic<bool> finished=false;
    std::promise<void> started;
    tasks.submit([&] {started.set_value();finished=true;}, [] {assert(false);}, [](std::exception_ptr) {assert(false);});
    started.get_future().wait();
    tasks.shutdown();assert(finished);tasks.poll();
    bool rejected=false;
    try {tasks.submit([] {}, [] {}, [](std::exception_ptr) {});} catch(const std::logic_error&) {rejected=true;}
    assert(rejected);
    tasks.restart();completed=false;
    tasks.submit([] {}, [&] {completed=true;throw std::runtime_error("callback failure");}, [](std::exception_ptr) {assert(false);});
    bool survived=false;
    tasks.submit([] {}, [&] {survived=true;}, [](std::exception_ptr) {assert(false);});
    bool propagated=false;
    const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(3);
    while(!propagated && std::chrono::steady_clock::now()<deadline) {
        try {tasks.poll();} catch(const std::runtime_error& e) {propagated=std::string(e.what())=="callback failure";}
    }
    assert(completed && propagated);
    finish([&]{return survived;});
    tasks.shutdown();

    tasks.restart();
    int cancellationCallbacks=0;
    std::promise<void> cooperativeStarted;
    std::atomic<bool> cooperativeStopped=false;
    auto control=tasks.submit([&](TaskControl token) {
        cooperativeStarted.set_value();
        while(!token.stopRequested()) std::this_thread::yield();
        cooperativeStopped=true;
        token.throwIfStopped();
    }, [] {assert(false);}, [&](std::exception_ptr error) {
        assert(std::this_thread::get_id()==owner);
        try {std::rethrow_exception(error);} catch(const TaskCancelled&) {++cancellationCallbacks;}
    });
    cooperativeStarted.get_future().wait();
    std::thread canceller([control] {control.cancel();});canceller.join();
    tasks.poll();tasks.poll();assert(cancellationCallbacks==1);
    tasks.shutdown();assert(cooperativeStopped);

    tasks.restart();
    std::atomic<bool> expiredWorkRan=false;
    int timeouts=0;
    tasks.submit([&] {expiredWorkRan=true;}, [] {assert(false);}, [&](std::exception_ptr error) {
        try {std::rethrow_exception(error);} catch(const TaskTimedOut&) {++timeouts;}
    }, std::chrono::steady_clock::now()-std::chrono::milliseconds(1));
    tasks.poll();tasks.poll();assert(timeouts==1);
    tasks.shutdown();assert(!expiredWorkRan);

    tasks.restart();
    std::promise<void> shutdownStarted;
    cooperativeStopped=false;
    tasks.submit([&](TaskControl token) {
        shutdownStarted.set_value();
        while(!token.stopRequested()) std::this_thread::yield();
        cooperativeStopped=true;
    }, [] {assert(false);}, [](std::exception_ptr) {assert(false);});
    shutdownStarted.get_future().wait();tasks.shutdown();assert(cooperativeStopped);

    {
        AsyncTasks scope;
        std::promise<void> scopeStarted;
        cooperativeStopped=false;
        scope.submit([&](TaskControl token) {
            scopeStarted.set_value();
            while(!token.stopRequested()) std::this_thread::yield();
            cooperativeStopped=true;
        }, [] {assert(false);}, [](std::exception_ptr) {assert(false);});
        scopeStarted.get_future().wait();
    }
    assert(cooperativeStopped);
    tasks.restart();
    bool nestedPollRejected=false;
    tasks.submit([] {}, [&] {
        try {tasks.poll();} catch(const std::logic_error&) {nestedPollRejected=true;}
    }, [](std::exception_ptr) {assert(false);});
    finish([&]{return nestedPollRejected;});
    bool restartRejected=false;
    tasks.submit([] {}, [&] {
        tasks.shutdown();
        try {tasks.restart();} catch(const std::logic_error&) {restartRejected=true;}
    }, [](std::exception_ptr) {assert(false);});
    finish([&]{return restartRejected;});
    tasks.restart();
    std::promise<void> unblock;
    auto blocked=unblock.get_future().share();
    std::promise<void> firstStarted,secondStarted;
    tasks.submit([&] {firstStarted.set_value();blocked.wait();}, [] {}, [](std::exception_ptr) {assert(false);});
    tasks.submit([&] {secondStarted.set_value();blocked.wait();}, [] {}, [](std::exception_ptr) {assert(false);});
    firstStarted.get_future().wait();secondStarted.get_future().wait();
    std::atomic<bool> queuedRan=false;
    bool queuedCancelled=false;
    auto queued=tasks.submit([&] {queuedRan=true;}, [] {assert(false);}, [&](std::exception_ptr error) {
        try {std::rethrow_exception(error);} catch(const TaskCancelled&) {queuedCancelled=true;}
    });
    queued.cancel();tasks.poll();assert(queuedCancelled);
    unblock.set_value();tasks.shutdown();assert(!queuedRan);
    AsyncTasks observed;
    stdlib::Promise<int> promised;
    int delivered=0;
    observed.observe(promised.get_future(),[&](int value) {assert(std::this_thread::get_id()==owner && value==17);++delivered;},[](std::exception_ptr) {assert(false);});
    {
        stdlib::NonBlockingFutureScope frame;
        for(int i=0;i<100;++i) observed.poll();
        assert(delivered==0);
        promised.set_value(17);assert(delivered==0);
        observed.poll();assert(delivered==1);
    }
    stdlib::Promise<void> promisedVoid;
    observed.observe(promisedVoid.get_future(),[&] {++delivered;},[](std::exception_ptr) {assert(false);});
    promisedVoid.set_value();observed.poll();assert(delivered==2);
    stdlib::Promise<std::unique_ptr<int>> ownedPromise;
    observed.observe(ownedPromise.get_future(),[&](std::unique_ptr<int> value) {assert(*value==31);++delivered;},[](std::exception_ptr) {assert(false);});
    ownedPromise.set_value(std::make_unique<int>(31));observed.poll();assert(delivered==3);
    stdlib::Promise<int> external;
    auto externalResult=external.get_future();
    bool cancelledObservation=false;
    auto watching=observed.observe(externalResult,[](int) {assert(false);},[&](std::exception_ptr error) {
        try {std::rethrow_exception(error);} catch(const TaskCancelled&) {cancelledObservation=true;}
    });
    watching.cancel();observed.poll();assert(cancelledObservation);
    external.set_value(18);assert(externalResult.get()==18);
    stdlib::Promise<int> afterStop;
    auto afterStopResult=afterStop.get_future();
    observed.observe(afterStopResult,[](int) {assert(false);},[](std::exception_ptr) {assert(false);});
    observed.shutdown();afterStop.set_value(19);assert(afterStopResult.get()==19);
    std::cout<<"PASS: completion polling, external futures, nonblocking observation, owner-thread callbacks, errors, move-only results, cancellation, deadlines, queued cancellation, shutdown/destruction and restart\n";
}
