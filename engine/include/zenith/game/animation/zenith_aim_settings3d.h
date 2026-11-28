#ifndef ZENITH_AIM_SETTINGS3D_H
#define ZENITH_AIM_SETTINGS3D_H

#include <array>
#include <atomic>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>

namespace zenith::game {

struct AimSettings3D {
    int sensitivityPercent = 100;
    bool invertY = false;

    static bool validSensitivity(int value) { return value >= 25 && value <= 250; }

    static AimSettings3D load(const std::filesystem::path& path) {
        if (path.empty()) return {};
        std::ifstream file(path, std::ios::binary);
        if (!file) return {};

        std::array<char, 64> data{};
        file.read(data.data(), static_cast<std::streamsize>(data.size()));
        if (file.bad() || file.gcount() == static_cast<std::streamsize>(data.size())) return {};

        std::istringstream input(std::string(data.data(), static_cast<size_t>(file.gcount())));
        std::string version, extra;
        int sensitivity = 0, invert = 0;
        if (!(input >> version >> sensitivity >> invert) || version != "zenith-aim-v1" ||
            !validSensitivity(sensitivity) || (invert != 0 && invert != 1) || (input >> extra)) return {};
        return {sensitivity, invert == 1};
    }

    bool save(const std::filesystem::path& path) const {
        if (path.empty() || !validSensitivity(sensitivityPercent)) return false;

        // Reserve a private staging directory so simultaneous saves never share a temporary file.
        static std::atomic<unsigned long long> sequence{0};
        const auto stamp = std::chrono::steady_clock::now().time_since_epoch().count();
        auto staging = path;
        staging += "." + std::to_string(stamp) + "." + std::to_string(sequence++) + ".tmp";
        std::error_code error;
        if (!std::filesystem::create_directory(staging, error)) return false;

        const auto temporary = staging / "aim.cfg";
        std::ofstream file(temporary, std::ios::binary);
        file << "zenith-aim-v1 " << sensitivityPercent << ' ' << (invertY ? 1 : 0) << '\n';
        file.close();
        bool saved = false;
        if (file) {
            std::filesystem::rename(temporary, path, error);
            saved = !error;
        }
        if (!saved) std::filesystem::remove(temporary, error);
        std::filesystem::remove(staging, error);
        return saved;
    }
};

} // namespace zenith::game

#endif
