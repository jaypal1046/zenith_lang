#ifndef ZENITH_ASYNC_TASKS_H
#define ZENITH_ASYNC_TASKS_H

#include "zenith/std/concurrency.hpp"
#include <deque>
#include <algorithm>
#include <array>
#include <filesystem>
#include <fstream>

namespace zenith {

class TaskCancelled : public std::runtime_error {
public:
    TaskCancelled():std::runtime_error("Task cancelled") {}
};

class TaskTimedOut : public std::runtime_error {
public:
    TaskTimedOut():std::runtime_error("Task deadline exceeded") {}
};

class TaskControl {
    struct State {
        std::atomic<bool> cancelled{false};
        std::chrono::steady_clock::time_point deadline;
        explicit State(std::chrono::steady_clock::time_point value):deadline(value) {}
    };
    std::shared_ptr<State> state_;
public:
    explicit TaskControl(std::chrono::steady_clock::time_point deadline=std::chrono::steady_clock::time_point::max())
        :state_(std::make_shared<State>(deadline)) {}
    TaskControl(const TaskControl&)=default;
    TaskControl& operator=(const TaskControl&)=default;
    void cancel() const {state_->cancelled=true;}
    bool stopRequested() const {return state_->cancelled || std::chrono::steady_clock::now()>=state_->deadline;}
    void throwIfStopped() const {
        if(state_->cancelled) throw TaskCancelled();
        if(std::chrono::steady_clock::now()>=state_->deadline) throw TaskTimedOut();
    }
};

inline std::string readFileBounded(const std::string& path,int maxBytes,const TaskControl& control) {
    control.throwIfStopped();
    if(path.empty() || path.find('\0')!=std::string::npos) throw std::invalid_argument("Invalid file path");
    if(maxBytes<=0 || maxBytes>32*1024*1024) throw std::invalid_argument("File limit must be between 1 byte and 32 MiB");
    const auto filePath=std::filesystem::u8path(path);
    std::error_code error;
    if(!std::filesystem::is_regular_file(filePath,error)) throw std::runtime_error("Not a readable regular file: "+path);
    const auto size=std::filesystem::file_size(filePath,error);
    if(error) throw std::runtime_error("Cannot determine file size: "+path);
    if(size>static_cast<uintmax_t>(maxBytes)) throw std::runtime_error("File exceeds byte limit: "+path);
    std::ifstream file(filePath,std::ios::binary);
    if(!file) throw std::runtime_error("Cannot open file: "+path);
    std::string result;
    result.reserve(static_cast<size_t>(size));
    std::array<char,64*1024> buffer;
    while(true) {
        control.throwIfStopped();
        const auto remaining=static_cast<size_t>(maxBytes)-result.size();
        file.read(buffer.data(),static_cast<std::streamsize>(std::min(buffer.size(),remaining+1)));
        const auto count=static_cast<size_t>(file.gcount());
        if(count>remaining) throw std::runtime_error("File exceeds byte limit: "+path);
        result.append(buffer.data(),count);
        control.throwIfStopped();
        if(file.bad() || (file.fail() && !file.eof())) throw std::runtime_error("Cannot read file: "+path);
        if(file.eof()) return result;
    }
}

class AsyncTasks {
    struct Pending {
        TaskControl control;
        std::function<bool()> deliver;
    };
    std::unique_ptr<stdlib::AsyncTaskExecutor> executor_;
    std::deque<Pending> pending_;
    std::thread::id owner_ = std::this_thread::get_id();
    bool stopped_ = false;
    bool polling_ = false;

    void requireOwner() const {
        if(std::this_thread::get_id()!=owner_) throw std::logic_error("AsyncTasks must be controlled from its owner thread");
    }
    template<class Future,class Done,class Failed>
    TaskControl queueResult(Future future,TaskControl control,Done done,Failed failed) {
        pending_.push_back({control, [future, control, done=std::move(done), failed=std::move(failed)]() mutable {
            try {control.throwIfStopped();} catch(...) {failed(std::current_exception());return true;}
            if(!future.is_ready()) return false;
            std::exception_ptr error;
            using R=decltype(future.get());
            if constexpr(std::is_void_v<R>) {
                try {future.get();} catch(...) {error=std::current_exception();}
                if(error) failed(error); else done();
            } else {
                std::optional<R> result;
                try {result.emplace(future.get());} catch(...) {error=std::current_exception();}
                if(error) failed(error); else done(std::move(*result));
            }
            return true;
        }});
        return control;
    }


public:
    ~AsyncTasks() {for(const auto& task:pending_) task.control.cancel();}

    template<class Work, class Done, class Failed>
    TaskControl submit(Work work, Done done, Failed failed,
                       std::chrono::steady_clock::time_point deadline=std::chrono::steady_clock::time_point::max()) {
        requireOwner();
        if(stopped_) throw std::logic_error("AsyncTasks has shut down");
        if(!executor_) executor_=std::make_unique<stdlib::AsyncTaskExecutor>(2);
        TaskControl control(deadline);
        auto future=executor_->submit([control, work=std::move(work)]() mutable {
            control.throwIfStopped();
            if constexpr(std::is_invocable_v<Work, TaskControl>) return work(control);
            else return work();
        });
        return queueResult(std::move(future),control,std::move(done),std::move(failed));
    }

    template<class T,class Done,class Failed>
    TaskControl observe(stdlib::Future<T> future,Done done,Failed failed,
                        std::chrono::steady_clock::time_point deadline=std::chrono::steady_clock::time_point::max()) {
        requireOwner();
        if(stopped_) throw std::logic_error("AsyncTasks has shut down");
        (void)future.is_ready();
        return queueResult(std::move(future),TaskControl(deadline),std::move(done),std::move(failed));
    }

    void poll() {
        requireOwner();
        if(polling_) throw std::logic_error("AsyncTasks polling cannot be nested");
        polling_=true;
        struct Reset {bool& flag;~Reset() {flag=false;}} reset{polling_};
        const auto count=pending_.size();
        for(size_t i=0;i<count && !stopped_;++i) {
            auto task=std::move(pending_.front());
            pending_.pop_front();
            if(!task.deliver()) pending_.push_back(std::move(task));
        }
    }

    void shutdown() {
        requireOwner();
        stopped_=true;
        for(const auto& task:pending_) task.control.cancel();
        pending_.clear();
        if(executor_) executor_->shutdown();
    }

    void restart() {
        requireOwner();
        if(polling_) throw std::logic_error("AsyncTasks cannot restart during completion dispatch");
        shutdown();
        executor_.reset();
        stopped_=false;
    }
};

} // namespace zenith
#endif
