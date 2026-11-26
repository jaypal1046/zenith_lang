#include "zenith/std/concurrency.hpp"
#include "zenith/game/zenith_null_safety.h"
#include <cassert>
#include <iostream>

template<class F> void mustThrow(F f) {
    bool threw=false;try {f();} catch(const std::exception&) {threw=true;}assert(threw);
}
struct NoDefault {
    int value;
    explicit NoDefault(int v):value(v) {}
};

int main() {
    using namespace zenith::stdlib;
    Future<int> empty;Future<void> emptyVoid;
    mustThrow([&]{empty.is_ready();});mustThrow([&]{empty.wait();});mustThrow([&]{empty.get();});
    mustThrow([&]{emptyVoid.is_ready();});mustThrow([&]{emptyVoid.wait();});mustThrow([&]{emptyVoid.get();});

    auto broken=[](auto& future) {
        assert(future.is_ready());
        try { future.get();assert(false); }
        catch(const std::future_error& error) { assert(error.code()==std::make_error_code(std::future_errc::broken_promise)); }
    };
    Future<int> abandoned;
    { Promise<int> producer;abandoned=producer.get_future(); }
    broken(abandoned);
    Future<void> abandonedVoid;
    { Promise<void> producer;abandonedVoid=producer.get_future(); }
    broken(abandonedVoid);
    Promise<int> survivor;
    auto copied=survivor.get_future();
    { auto producerCopy=survivor; }
    assert(!copied.is_ready());survivor.set_value(19);assert(copied.get()==19);
    Future<int> replaced;
    { Promise<int> producer;replaced=producer.get_future();producer=Promise<int>();assert(replaced.is_ready()); }
    broken(replaced);
    std::future<void> awakened;
    {
        Promise<void> producer;
        auto result=producer.get_future();
        awakened=std::async(std::launch::async,[result]() mutable {
            result.wait();
            try { result.get();assert(false); }
            catch(const std::future_error& error) { assert(error.code()==std::make_error_code(std::future_errc::broken_promise)); }
        });
    }
    assert(awakened.wait_for(std::chrono::seconds(2))==std::future_status::ready);awakened.get();

    std::atomic<int> finished{0};
    {
        AsyncWorkerGroup workers;
        workers.launch([&] {
            workers.launch([&] { ++finished; });
            ++finished;
        });
        workers.shutdown();
        assert(finished==2);
        mustThrow([&] { workers.launch([] {}); });
    }
    try {
        AsyncWorkerGroup workers;
        workers.launch([&] { ++finished; });
        throw std::runtime_error("scope failed");
    } catch(const std::runtime_error&) {}
    assert(finished==3);
    Promise<int> framePromise;
    auto frameResult=framePromise.get_future();
    Promise<void> frameVoidPromise;
    auto frameVoid=frameVoidPromise.get_future();
    {
        NonBlockingFutureScope frame;
        mustThrow([&] { frameResult.wait(); });
        mustThrow([&] { zenith::await_val(frameResult); });
        mustThrow([&] { frameVoid.wait(); });
        mustThrow([&] { zenith::await_val(frameVoid); });
        { NonBlockingFutureScope nested;mustThrow([&] { frameResult.get(); }); }
        mustThrow([&] { frameResult.get(); });
        auto worker=std::async(std::launch::async,[&] { return frameResult.get(); });
        framePromise.set_value(23);
        assert(worker.get()==23);
        frameVoidPromise.set_value();zenith::await_val(frameVoid);
        Promise<int> ready;ready.set_value(24);
        assert(zenith::await_val(ready.get_future())==24);
    }
    Promise<int> restored;
    auto restoredResult=restored.get_future();
    auto producer=std::async(std::launch::async,[&] { restored.set_value(25); });
    assert(restoredResult.get()==25);producer.get();

    AsyncTaskExecutor executor(0);
    auto value=executor.submit([]{return 42;});assert(zenith::await_val(value)==42);
    mustThrow([&]{value.get();});
    Promise<int> promise;mustThrow([&]{promise.set_exception(nullptr);});promise.set_value(3);assert(promise.get_future().get()==3);
    Promise<void> voidPromise;mustThrow([&]{voidPromise.set_exception(nullptr);});voidPromise.set_value();
    auto voidResult=voidPromise.get_future();voidResult.get();mustThrow([&]{voidResult.get();});
    auto failure=executor.submit([]()->int {throw std::runtime_error("task failed");});
    try {failure.get();assert(false);} catch(const std::runtime_error& e) {assert(std::string(e.what())=="task failed");}
    auto nothing=executor.submit([]{});zenith::await_val(nothing);
    auto draining=executor.submit([]{return 7;});executor.shutdown();assert(draining.get()==7);
    executor.shutdown();mustThrow([&]{executor.submit([]{});});

    Channel<int> stream(1);
    assert(stream.try_send(1) && !stream.try_send(2));
    auto sender=std::async(std::launch::async,[&]{mustThrow([&]{stream.send(2);});});
    stream.close();assert(sender.wait_for(std::chrono::seconds(2))==std::future_status::ready);sender.get();
    assert(stream.receive()==1 && !stream.try_receive() && !stream.try_send(3));
    mustThrow([&]{stream.receive();});
    Channel<int> waiting;
    auto receiver=std::async(std::launch::async,[&]{mustThrow([&]{waiting.receive();});});
    waiting.close();assert(receiver.wait_for(std::chrono::seconds(2))==std::future_status::ready);receiver.get();

    Option<NoDefault> none;assert(none.is_none());mustThrow([&]{none.value();});
    auto some=Option<NoDefault>::some(NoDefault(9));assert(some.value().value==9);
    Option<std::unique_ptr<int>> owned(std::make_unique<int>(5));assert(*owned.value()==5);
    zenith::Option<NoDefault> sdkNone;assert(sdkNone.isNone());mustThrow([&]{sdkNone.unwrap();});
    zenith::Option<NoDefault> sdkSome(NoDefault(4));assert(sdkSome.unwrap().value==4);
    zenith::SafeRef<int> reference;assert(!reference.isValid());mustThrow([&]{reference.valueOrThrow();});
    int number=3;reference=zenith::SafeRef<int>(&number);reference.with([](int& v){v=8;});assert(number==8);
    std::cout<<"PASS: empty/abandoned futures, producer copies, waiter wakeup, nonblocking frame-thread guard, task results/errors, zero-worker fallback, shutdown draining/rejection, bounded channel close, optional values and null references\n";
}
