#ifndef ZENITH_STUDIO_INPUT_H
#define ZENITH_STUDIO_INPUT_H

#include "../zenith_window.h"
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <map>
#include <string>
#include <vector>

namespace zenith {

struct StudioInputAction {
    std::string name;
    std::string keyboard;
    std::string mouse;
    std::string controller;
};

class StudioInputActions {
public:
    std::vector<StudioInputAction> actions;

    static StudioInputActions& instance() {
        static StudioInputActions inst;
        return inst;
    }

    bool loadFromFile(const std::filesystem::path& path) {
        std::ifstream file(path);
        if (!file) return false;
        std::string firstLine;
        if (!std::getline(file, firstLine)) return false;
        while (!firstLine.empty() && (firstLine.back() == '\r' || firstLine.back() == '\n')) firstLine.pop_back();
        if (firstLine != "// ZENITH_INPUT_ACTIONS_V1") return false;

        auto trim = [](std::string s) {
            size_t a = s.find_first_not_of(" \t\r\n");
            if (a == std::string::npos) return std::string{};
            size_t b = s.find_last_not_of(" \t\r\n");
            return s.substr(a, b - a + 1);
        };
        auto unquote = [](const std::string& s, std::string& out) -> bool {
            if (s.size() < 2 || s.front() != '"' || s.back() != '"') return false;
            out.clear();
            for (size_t i = 1; i + 1 < s.size(); ++i) {
                if (s[i] == '\\' && i + 2 < s.size()) { ++i; out.push_back(s[i]); }
                else out.push_back(s[i]);
            }
            return true;
        };

        std::vector<StudioInputAction> parsed;
        StudioInputAction cur;
        bool inBlock = false;
        std::string raw;
        while (std::getline(file, raw)) {
            std::string t = trim(raw);
            if (t.empty() || t.rfind("//", 0) == 0) continue;
            if (!inBlock) {
                if (t.rfind("Void ", 0) == 0 && t.back() == '{') {
                    cur = StudioInputAction{};
                    inBlock = true;
                }
                continue;
            }
            if (t == "}") {
                if (!cur.name.empty()) parsed.push_back(std::move(cur));
                inBlock = false;
                continue;
            }
            if (t.back() != ';') continue;
            t.pop_back();
            size_t eq = t.find('=');
            if (eq == std::string::npos) continue;
            std::string lhs = trim(t.substr(0, eq));
            std::string rhs = trim(t.substr(eq + 1));
            size_t sp = lhs.find(' ');
            if (sp == std::string::npos) continue;
            std::string field = trim(lhs.substr(sp + 1));
            std::string v;
            if (field == "name" && unquote(rhs, v)) cur.name = v;
            else if (field == "keyboard" && unquote(rhs, v)) cur.keyboard = v;
            else if (field == "mouse" && unquote(rhs, v)) cur.mouse = v;
            else if (field == "controller" && unquote(rhs, v)) cur.controller = v;
        }
        actions = std::move(parsed);
        return true;
    }

    const StudioInputAction* findAction(const std::string& name) const {
        for (const auto& a : actions) {
            if (a.name == name) return &a;
        }
        return nullptr;
    }

    static bool evalGamepadBinding(
        const std::string& binding,
        uint16_t buttons,
        uint8_t leftTrig,
        uint8_t rightTrig,
        int16_t lx,
        int16_t ly,
        int16_t rx,
        int16_t ry) {
        if (binding.empty()) return false;
        if (binding == "GamepadA") return (buttons & 0x1000) != 0;
        if (binding == "GamepadB") return (buttons & 0x2000) != 0;
        if (binding == "GamepadX") return (buttons & 0x4000) != 0;
        if (binding == "GamepadY") return (buttons & 0x8000) != 0;
        if (binding == "DPadUp") return (buttons & 0x0001) != 0;
        if (binding == "DPadDown") return (buttons & 0x0002) != 0;
        if (binding == "DPadLeft") return (buttons & 0x0004) != 0;
        if (binding == "DPadRight") return (buttons & 0x0008) != 0;
        if (binding == "Start") return (buttons & 0x0010) != 0;
        if (binding == "Back") return (buttons & 0x0020) != 0;
        if (binding == "LeftThumb") return (buttons & 0x0040) != 0;
        if (binding == "RightThumb") return (buttons & 0x0080) != 0;
        if (binding == "LeftShoulder") return (buttons & 0x0100) != 0;
        if (binding == "RightShoulder") return (buttons & 0x0200) != 0;
        if (binding == "LeftTrigger") return leftTrig > 30;
        if (binding == "RightTrigger") return rightTrig > 30;
        if (binding == "LeftStickX") return lx > 8000 || lx < -8000;
        if (binding == "LeftStickY") return ly > 8000 || ly < -8000;
        if (binding == "RightStickX") return rx > 8000 || rx < -8000;
        if (binding == "RightStickY") return ry > 8000 || ry < -8000;
        return false;
    }

    bool isActionDown(const std::string& name) const {
        const auto* a = findAction(name);
        if (!a) return false;
#ifdef _WIN32
        if (!a->keyboard.empty()) {
            int vk = mapKey(a->keyboard);
            if (vk != 0 && (GetAsyncKeyState(vk) & 0x8000) != 0) return true;
        }
        if (!a->mouse.empty()) {
            int vk = (a->mouse == "LeftClick") ? VK_LBUTTON : (a->mouse == "RightClick" ? VK_RBUTTON : 0);
            if (vk != 0 && (GetAsyncKeyState(vk) & 0x8000) != 0) return true;
        }
        if (!a->controller.empty() && isControllerBindingDown(a->controller)) {
            return true;
        }
#endif
        return false;
    }

    void poll() {
        std::error_code ec;
        if (!checked_) {
            checked_ = true;
            if (const auto* env = _wgetenv(L"ZENITH_STUDIO_INPUT"); env && *env) {
                inputPath_ = env;
            } else if (const auto* edits = _wgetenv(L"ZENITH_SCENE_EDITS"); edits && *edits) {
                auto cand = std::filesystem::path(edits).parent_path() / "zenith.input.zen";
                if (std::filesystem::exists(cand, ec)) inputPath_ = cand;
            }
            if (inputPath_.empty() && std::filesystem::exists("zenith.input.zen", ec)) {
                inputPath_ = "zenith.input.zen";
            }
        }
        if (inputPath_.empty() || !std::filesystem::exists(inputPath_, ec)) return;
        auto mtime = std::filesystem::last_write_time(inputPath_, ec);
        if (!ec && mtime != lastWrite_) {
            if (loadFromFile(inputPath_)) lastWrite_ = mtime;
        }
    }

private:
    std::filesystem::path inputPath_;
    std::filesystem::file_time_type lastWrite_{};
    bool checked_ = false;

#ifdef _WIN32
    static int mapKey(const std::string& key) {
        if (key == "Space") return VK_SPACE;
        if (key == "Enter" || key == "Return") return VK_RETURN;
        if (key == "LeftShift" || key == "Shift") return VK_SHIFT;
        if (key == "Escape") return VK_ESCAPE;
        if (key.size() == 1 && key[0] >= 'A' && key[0] <= 'Z') return static_cast<unsigned char>(key[0]);
        if (key.size() == 1 && key[0] >= 'a' && key[0] <= 'z') return static_cast<unsigned char>(key[0] - 32);
        return 0;
    }

    static bool isControllerBindingDown(const std::string& binding) {
        struct XGamepad {
            uint16_t wButtons;
            uint8_t bLeftTrigger;
            uint8_t bRightTrigger;
            int16_t sThumbLX;
            int16_t sThumbLY;
            int16_t sThumbRX;
            int16_t sThumbRY;
        };
        struct XState {
            uint32_t dwPacketNumber;
            XGamepad Gamepad;
        };
        using FnGetState = uint32_t(__stdcall*)(uint32_t, XState*);
        static FnGetState pGetState = []() -> FnGetState {
            HMODULE mod = LoadLibraryA("xinput1_4.dll");
            if (!mod) mod = LoadLibraryA("xinput9_1_0.dll");
            return mod ? reinterpret_cast<FnGetState>(GetProcAddress(mod, "XInputGetState")) : nullptr;
        }();
        if (!pGetState) return false;
        for (uint32_t pad = 0; pad < 4; ++pad) {
            XState st{};
            if (pGetState(pad, &st) == 0) {
                const auto& g = st.Gamepad;
                if (evalGamepadBinding(binding, g.wButtons, g.bLeftTrigger, g.bRightTrigger, g.sThumbLX, g.sThumbLY, g.sThumbRX, g.sThumbRY)) {
                    return true;
                }
            }
        }
        return false;
    }
#endif
};

} // namespace zenith

#endif
