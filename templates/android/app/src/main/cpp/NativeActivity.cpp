#include <android/log.h>
#include <android/native_activity.h>

#include <atomic>
#include <exception>
#include <thread>

int zenith_android_main();

extern "C" JNIEXPORT void ANativeActivity_onCreate(ANativeActivity*, void*, size_t) {
    static std::atomic_flag running = ATOMIC_FLAG_INIT;
    if (running.test_and_set()) return;

    try {
        std::thread([] {
            try {
                const int status = zenith_android_main();
                __android_log_print(ANDROID_LOG_INFO, "ZenithAndroid", "Zenith exited with code %d", status);
            } catch (const std::exception& error) {
                __android_log_print(ANDROID_LOG_ERROR, "ZenithAndroid", "%s", error.what());
            } catch (...) {
                __android_log_write(ANDROID_LOG_ERROR, "ZenithAndroid", "Zenith failed with an unknown exception");
            }
            running.clear();
        }).detach();
    } catch (const std::exception& error) {
        running.clear();
        __android_log_print(ANDROID_LOG_ERROR, "ZenithAndroid", "%s", error.what());
    }
}
