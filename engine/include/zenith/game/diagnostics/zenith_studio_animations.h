#ifndef ZENITH_STUDIO_ANIMATIONS_H
#define ZENITH_STUDIO_ANIMATIONS_H

#include "../zenith_world.h"
#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

namespace zenith {

struct StudioKeyframe {
    float time = 0.0f;
    physics::Vec3 position{0.0f, 0.0f, 0.0f};
    physics::Vec3 rotation{0.0f, 0.0f, 0.0f};
    physics::Vec3 scale{1.0f, 1.0f, 1.0f};
};

struct StudioAnimClip {
    std::string targetId;
    std::string targetName;
    float duration = 2.0f;
    bool loop = true;
    std::vector<StudioKeyframe> keyframes;

    StudioKeyframe sample(float time) const {
        if (keyframes.empty()) return {};
        float t = (loop && duration > 0.0f) ? std::fmod(std::max(0.0f, time), duration)
                                            : std::clamp(time, 0.0f, std::max(0.001f, duration));
        if (keyframes.size() == 1 || t <= keyframes.front().time) return keyframes.front();
        if (t >= keyframes.back().time) return keyframes.back();
        for (size_t i = 0; i + 1 < keyframes.size(); ++i) {
            const auto& a = keyframes[i];
            const auto& b = keyframes[i + 1];
            if (t >= a.time && t <= b.time) {
                float span = std::max(0.0001f, b.time - a.time);
                float alpha = std::clamp((t - a.time) / span, 0.0f, 1.0f);
                auto lerp3 = [&](const physics::Vec3& u, const physics::Vec3& v) {
                    return physics::Vec3{
                        u.x + (v.x - u.x) * alpha,
                        u.y + (v.y - u.y) * alpha,
                        u.z + (v.z - u.z) * alpha
                    };
                };
                return StudioKeyframe{t, lerp3(a.position, b.position), lerp3(a.rotation, b.rotation), lerp3(a.scale, b.scale)};
            }
        }
        return keyframes.back();
    }
};

struct StudioAnimTransition {
    std::string fromState;
    std::string toState;
    std::string condition;
    float blendSecs = 0.2f;
};

struct StudioCharacterStateMachine {
    std::string idleClip = "idle";
    std::string walkClip = "walk";
    std::string runClip = "run";
    float walkThreshold = 0.1f;
    float runThreshold = 3.5f;
    std::vector<StudioAnimTransition> transitions;

    std::string targetState(float speed) const {
        if (speed > runThreshold) return "run";
        if (speed > walkThreshold) return "walk";
        return "idle";
    }

    const std::string& clipForState(const std::string& state) const {
        if (state == "run") return runClip;
        if (state == "walk") return walkClip;
        return idleClip;
    }

    float blendFor(const std::string& fromState, const std::string& toState) const {
        for (const auto& t : transitions) {
            if (t.fromState == fromState && t.toState == toState) return t.blendSecs;
        }
        return 0.2f;
    }
};

class StudioAnimations {
public:
    std::vector<StudioAnimClip> clips;
    StudioCharacterStateMachine stateMachine;
    float elapsed = 0.0f;

    bool loadFromFile(const std::filesystem::path& path) {
        std::ifstream file(path);
        if (!file) return false;
        std::string firstLine;
        if (!std::getline(file, firstLine)) return false;
        while (!firstLine.empty() && (firstLine.back() == '\r' || firstLine.back() == '\n')) firstLine.pop_back();
        if (firstLine != "// ZENITH_ANIMATIONS_V1") return false;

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
        auto parseVec3 = [](const std::string& s, physics::Vec3& out) -> bool {
            if (s.rfind("Vec3(", 0) != 0 || s.back() != ')') return false;
            std::string inner = s.substr(5, s.size() - 6);
            for (char& c : inner) if (c == ',') c = ' ';
            std::istringstream ss(inner);
            return static_cast<bool>(ss >> out.x >> out.y >> out.z);
        };

        StudioCharacterStateMachine sm;
        std::vector<StudioAnimClip> parsedClips;
        std::string blockKind;
        std::string kfTargetId, kfTargetName;
        float kfDur = 2.0f;
        bool kfLoop = true;
        StudioKeyframe kfCur;
        StudioAnimTransition trCur;

        std::string raw;
        while (std::getline(file, raw)) {
            std::string t = trim(raw);
            if (t.empty() || t.rfind("//", 0) == 0) continue;
            if (blockKind.empty()) {
                if (t.rfind("Void stateMachine", 0) == 0) blockKind = "sm";
                else if (t.rfind("Void transition", 0) == 0) {
                    blockKind = "tr";
                    trCur = StudioAnimTransition{};
                }
                else if (t.rfind("Void keyframe", 0) == 0) {
                    blockKind = "kf";
                    kfTargetId.clear(); kfTargetName.clear();
                    kfDur = 2.0f; kfLoop = true; kfCur = StudioKeyframe{};
                } else if (t.rfind("Void ", 0) == 0) {
                    blockKind = "other";
                }
                continue;
            }
            if (t == "}") {
                if (blockKind == "tr" && !trCur.fromState.empty() && !trCur.toState.empty()) {
                    sm.transitions.push_back(std::move(trCur));
                } else if (blockKind == "kf" && !kfTargetId.empty()) {
                    auto it = std::find_if(parsedClips.begin(), parsedClips.end(), [&](const StudioAnimClip& c) {
                        return c.targetId == kfTargetId;
                    });
                    if (it != parsedClips.end()) {
                        it->keyframes.push_back(kfCur);
                    } else {
                        parsedClips.push_back(StudioAnimClip{kfTargetId, kfTargetName, kfDur, kfLoop, {kfCur}});
                    }
                }
                blockKind.clear();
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
            if (blockKind == "sm") {
                if (field == "idleClip" && unquote(rhs, v)) sm.idleClip = v;
                else if (field == "walkClip" && unquote(rhs, v)) sm.walkClip = v;
                else if (field == "runClip" && unquote(rhs, v)) sm.runClip = v;
                else if (field == "walkThreshold") try { sm.walkThreshold = std::stof(rhs); } catch (...) {}
                else if (field == "runThreshold") try { sm.runThreshold = std::stof(rhs); } catch (...) {}
            } else if (blockKind == "tr") {
                if (field == "from" && unquote(rhs, v)) trCur.fromState = v;
                else if (field == "to" && unquote(rhs, v)) trCur.toState = v;
                else if (field == "condition" && unquote(rhs, v)) trCur.condition = v;
                else if (field == "blend") try { trCur.blendSecs = std::stof(rhs); } catch (...) {}
            } else if (blockKind == "kf") {
                if (field == "targetId" && unquote(rhs, v)) kfTargetId = v;
                else if (field == "targetName" && unquote(rhs, v)) kfTargetName = v;
                else if (field == "duration") try { kfDur = std::stof(rhs); } catch (...) {}
                else if (field == "loop") kfLoop = (rhs == "true");
                else if (field == "time") try { kfCur.time = std::stof(rhs); } catch (...) {}
                else if (field == "position") parseVec3(rhs, kfCur.position);
                else if (field == "rotation") parseVec3(rhs, kfCur.rotation);
                else if (field == "scale") parseVec3(rhs, kfCur.scale);
            }
        }
        for (auto& c : parsedClips) {
            std::sort(c.keyframes.begin(), c.keyframes.end(), [](const StudioKeyframe& a, const StudioKeyframe& b) {
                return a.time < b.time;
            });
        }
        stateMachine = std::move(sm);
        clips = std::move(parsedClips);
        return true;
    }

    void update(game::World& world, float dt) {
        refreshFromDisk();
        elapsed += std::max(0.0f, dt);
        for (const auto& clip : clips) {
            if (clip.keyframes.empty()) continue;
            auto ent = world.findByStableId(clip.targetId);
            if (!ent && !clip.targetName.empty()) ent = world.findByName(clip.targetName);
            if (!ent) continue;
            if (auto* tr = world.getTransform3D(*ent)) {
                const auto pose = clip.sample(elapsed);
                tr->position = pose.position;
                tr->rotation = pose.rotation;
                tr->scale = pose.scale;
            }
        }
        // Apply authored CharacterStateMachine (idle / walk / run transitions) to animated characters.
        for (auto entity : world.meshEntities3D()) {
            auto* mesh = world.getMeshRenderer3D(entity);
            if (!mesh || !mesh->animator) continue;
            float speed = 0.0f;
            if (const auto* ch = world.getCharacter3D(entity)) {
                speed = std::hypot(ch->moveInput.x, ch->moveInput.z) * ch->moveSpeed;
            }
            const std::string nextState = stateMachine.targetState(speed);
            const std::string& targetClip = stateMachine.clipForState(nextState);
            const auto* curClip = mesh->animator->currentClip();
            const std::string curState = (curClip && curClip->name == stateMachine.runClip) ? "run"
                : (curClip && curClip->name == stateMachine.walkClip) ? "walk" : "idle";
            if (!curClip || curClip->name != targetClip) {
                const float blend = stateMachine.blendFor(curState, nextState);
                mesh->animator->play(targetClip, true, blend);
            }
        }
    }

private:
    std::filesystem::path animPath_;
    std::filesystem::file_time_type lastWrite_{};
    bool checked_ = false;

    void refreshFromDisk() {
        std::error_code ec;
        if (!checked_) {
            checked_ = true;
            if (const auto* env = _wgetenv(L"ZENITH_STUDIO_ANIMATIONS"); env && *env) {
                animPath_ = env;
            } else if (const auto* edits = _wgetenv(L"ZENITH_SCENE_EDITS"); edits && *edits) {
                auto cand = std::filesystem::path(edits).parent_path() / "zenith.animations.zen";
                if (std::filesystem::exists(cand, ec)) animPath_ = cand;
            }
            if (animPath_.empty() && std::filesystem::exists("zenith.animations.zen", ec)) {
                animPath_ = "zenith.animations.zen";
            }
        }
        if (animPath_.empty() || !std::filesystem::exists(animPath_, ec)) return;
        auto mtime = std::filesystem::last_write_time(animPath_, ec);
        if (!ec && mtime != lastWrite_) {
            if (loadFromFile(animPath_)) lastWrite_ = mtime;
        }
    }
};

} // namespace zenith

#endif
