#pragma once

namespace zenith::platform {

#ifdef ZENITH_WINDOWS_INTEGRATION
// Defined by the project's windows/src/integrations.cpp.
void onEvent(const char* name, const char* payload) noexcept;

class EventScope {
public:
    EventScope() { onEvent("app:startup", ""); }
    ~EventScope() { onEvent("app:shutdown", ""); }

    EventScope(const EventScope&) = delete;
    EventScope& operator=(const EventScope&) = delete;
};
#endif

} // namespace zenith::platform

extern "C" inline void _zenith_builtin_emitPlatformEvent(const char* name, const char* payload) {
#ifdef ZENITH_WINDOWS_INTEGRATION
    zenith::platform::onEvent(name, payload);
#else
    (void)name;
    (void)payload;
#endif
}
