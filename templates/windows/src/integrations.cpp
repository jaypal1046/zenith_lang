#include "zenith/std/platform.hpp"

void zenith::platform::onEvent(const char* name, const char* payload) noexcept {
    // Initialize a Windows SDK on "app:startup", handle game events, and
    // release SDK resources on "app:shutdown".
    (void)name;
    (void)payload;
}
