#include <CoreFoundation/CoreFoundation.h>

#include <cstdint>
#include <filesystem>
#include <system_error>

int zenith_game_main();

int main() {
    if (const auto bundle = CFBundleGetMainBundle()) {
        if (const auto resources = CFBundleCopyResourcesDirectoryURL(bundle)) {
            std::uint8_t path[4096];
            if (CFURLGetFileSystemRepresentation(resources, true, path, sizeof(path))) {
                std::error_code error;
                std::filesystem::current_path(reinterpret_cast<const char*>(path), error);
            }
            CFRelease(resources);
        }
    }
    return zenith_game_main();
}
