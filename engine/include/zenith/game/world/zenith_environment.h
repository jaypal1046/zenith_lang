#ifndef ZENITH_ENVIRONMENT_H
#define ZENITH_ENVIRONMENT_H

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdint>
#include <string>
#include <vector>

namespace zenith {
namespace game {

namespace env_detail {

inline std::string toLower(std::string value) {
    for (char& ch : value) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return value;
}

inline float clamp01(float v) {
    return std::max(0.0f, std::min(1.0f, v));
}

inline float lerp(float a, float b, float t) {
    return a + (b - a) * t;
}

struct RgbColor {
    float r = 1.0f;
    float g = 1.0f;
    float b = 1.0f;
    float a = 1.0f;
};

inline RgbColor rgb(float r, float g, float b, float a = 1.0f) {
    return {clamp01(r), clamp01(g), clamp01(b), clamp01(a)};
}

inline RgbColor lerpRgb(const RgbColor& a, const RgbColor& b, float t) {
    const float k = clamp01(t);
    return {lerp(a.r, b.r, k), lerp(a.g, b.g, k), lerp(a.b, b.b, k), lerp(a.a, b.a, k)};
}

inline RgbColor parseColorOr(const std::string& hexOrName, const RgbColor& fallback) {
    if (hexOrName.empty()) return fallback;
    const std::string lower = toLower(hexOrName);
    if (lower == "white") return {1.0f, 1.0f, 1.0f, 1.0f};
    if (lower == "black") return {0.05f, 0.05f, 0.08f, 1.0f};
    if (lower == "red") return {0.92f, 0.25f, 0.25f, 1.0f};
    if (lower == "green") return {0.25f, 0.82f, 0.38f, 1.0f};
    if (lower == "blue") return {0.24f, 0.56f, 0.96f, 1.0f};
    if (lower == "yellow") return {0.98f, 0.86f, 0.28f, 1.0f};
    if (lower == "orange") return {0.98f, 0.58f, 0.18f, 1.0f};
    if (lower == "cyan") return {0.22f, 0.86f, 0.94f, 1.0f};
    if (lower == "pink") return {0.96f, 0.58f, 0.72f, 1.0f};
    if (lower == "purple") return {0.66f, 0.36f, 0.92f, 1.0f};

    if (lower[0] == '#' && (lower.size() == 7 || lower.size() == 9)) {
        auto hexByte = [&](size_t idx) -> float {
            auto hexVal = [](char c) -> int {
                if (c >= '0' && c <= '9') return c - '0';
                if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
                return 0;
            };
            return static_cast<float>((hexVal(lower[idx]) << 4) | hexVal(lower[idx + 1])) / 255.0f;
        };
        float a = (lower.size() == 9) ? hexByte(7) : 1.0f;
        return {hexByte(1), hexByte(3), hexByte(5), a};
    }
    return fallback;
}

inline float hash01(uint32_t seed) {
    seed ^= seed >> 16;
    seed *= 0x7feb352du;
    seed ^= seed >> 15;
    seed *= 0x846ca68bu;
    seed ^= seed >> 16;
    return static_cast<float>(seed & 0x00FFFFFFu) / static_cast<float>(0x01000000u);
}

} // namespace env_detail

struct WindState2D {
    std::string type = "breeze";
    float dirX = 1.0f;
    float dirY = 0.0f;
    float baseSpeed = 2.5f;
    float gustStrength = 1.2f;
    float gustFrequency = 0.85f;
    float turbulence = 0.6f;
    float time = 0.0f;

    void applyPreset(const std::string& preset, float speedOverride = -1.0f, float angleDeg = 0.0f) {
        const std::string kind = env_detail::toLower(preset);
        type = kind.empty() ? "breeze" : kind;
        const float rad = angleDeg * 3.14159265f / 180.0f;
        dirX = std::cos(rad);
        dirY = std::sin(rad);

        if (type == "calm" || type == "none") {
            baseSpeed = 0.25f; gustStrength = 0.1f; gustFrequency = 0.35f; turbulence = 0.1f;
        } else if (type == "gale" || type == "strong") {
            baseSpeed = 7.5f; gustStrength = 3.2f; gustFrequency = 1.4f; turbulence = 1.3f;
        } else if (type == "storm") {
            baseSpeed = 11.5f; gustStrength = 5.5f; gustFrequency = 2.1f; turbulence = 2.2f;
        } else if (type == "gusty") {
            baseSpeed = 3.8f; gustStrength = 4.5f; gustFrequency = 1.75f; turbulence = 1.6f;
        } else {
            type = "breeze";
            baseSpeed = 2.5f; gustStrength = 1.2f; gustFrequency = 0.85f; turbulence = 0.6f;
        }

        if (speedOverride >= 0.0f) {
            baseSpeed = speedOverride;
        }
    }

    void update(float dt) {
        time += dt;
    }

    float sampleSpeed(float worldX = 0.0f, float worldY = 0.0f) const {
        const float gust = std::sin(time * gustFrequency + worldX * 0.17f) * 0.65f +
                           std::sin(time * (gustFrequency * 1.93f) + worldY * 0.23f + 1.3f) * 0.35f;
        const float ripple = std::sin(time * 2.6f + worldX * 0.45f - worldY * 0.15f) * turbulence;
        return std::max(0.0f, baseSpeed + gust * gustStrength + ripple * 0.5f);
    }

    float currentX(float worldX = 0.0f, float worldY = 0.0f) const {
        return dirX * sampleSpeed(worldX, worldY);
    }

    float currentY(float worldX = 0.0f, float worldY = 0.0f) const {
        return dirY * sampleSpeed(worldX, worldY);
    }
};

struct AirParticle2D {
    float x = 0.0f;
    float y = 0.0f;
    float size = 0.08f;
    float phase = 0.0f;
    float speedScale = 1.0f;
};

struct AirState2D {
    std::string type = "clear";
    float density = 0.15f;
    float intensity = 0.4f;
    float drag = 0.05f;
    env_detail::RgbColor particleColor = {1.0f, 0.98f, 0.88f, 0.55f};
    env_detail::RgbColor hazeColor = {0.75f, 0.85f, 0.95f, 0.0f};
    std::vector<AirParticle2D> particles;

    void applyPreset(const std::string& preset, float densityOverride = -1.0f, float intensityOverride = -1.0f) {
        const std::string kind = env_detail::toLower(preset);
        type = kind.empty() ? "clear" : kind;
        int count = 20;

        if (type == "mist") {
            density = 0.45f; intensity = 0.55f; drag = 0.12f; count = 36;
            particleColor = {0.88f, 0.94f, 1.0f, 0.42f};
            hazeColor = {0.78f, 0.86f, 0.94f, 0.12f};
        } else if (type == "fog") {
            density = 0.82f; intensity = 0.85f; drag = 0.22f; count = 48;
            particleColor = {0.85f, 0.89f, 0.93f, 0.50f};
            hazeColor = {0.72f, 0.78f, 0.85f, 0.26f};
        } else if (type == "dust") {
            density = 0.50f; intensity = 0.65f; drag = 0.14f; count = 42;
            particleColor = {0.92f, 0.80f, 0.56f, 0.55f};
            hazeColor = {0.82f, 0.68f, 0.45f, 0.10f};
        } else if (type == "pollen") {
            density = 0.35f; intensity = 0.70f; drag = 0.08f; count = 44;
            particleColor = {0.98f, 0.94f, 0.52f, 0.72f};
            hazeColor = {0.95f, 0.92f, 0.68f, 0.05f};
        } else if (type == "ash") {
            density = 0.62f; intensity = 0.75f; drag = 0.18f; count = 52;
            particleColor = {0.95f, 0.52f, 0.28f, 0.75f};
            hazeColor = {0.35f, 0.26f, 0.24f, 0.16f};
        } else if (type == "rain_mist" || type == "humid") {
            density = 0.68f; intensity = 0.78f; drag = 0.16f; count = 56;
            particleColor = {0.76f, 0.88f, 0.98f, 0.52f};
            hazeColor = {0.55f, 0.68f, 0.82f, 0.16f};
        } else {
            type = "clear";
            density = 0.10f; intensity = 0.25f; drag = 0.04f; count = 16;
            particleColor = {1.0f, 0.98f, 0.90f, 0.35f};
            hazeColor = {0.80f, 0.90f, 1.0f, 0.0f};
        }

        if (densityOverride >= 0.0f) {
            density = env_detail::clamp01(densityOverride);
            drag = density * 0.28f;
        }
        if (intensityOverride >= 0.0f) {
            intensity = env_detail::clamp01(intensityOverride);
            count = static_cast<int>(12 + intensity * 60.0f);
        }

        particles.resize(static_cast<size_t>(std::max(0, count)));
        for (size_t i = 0; i < particles.size(); ++i) {
            const uint32_t s = static_cast<uint32_t>(i * 977 + 131);
            particles[i].x = env_detail::hash01(s) * 28.0f - 2.0f;
            particles[i].y = env_detail::hash01(s + 1) * 18.0f - 1.0f;
            particles[i].size = 0.05f + env_detail::hash01(s + 2) * 0.11f;
            particles[i].phase = env_detail::hash01(s + 3) * 6.28318f;
            particles[i].speedScale = 0.6f + env_detail::hash01(s + 4) * 0.8f;
        }
    }

    void update(float dt, const WindState2D& wind, float minX, float maxX, float minY, float maxY) {
        const float spanX = std::max(8.0f, maxX - minX);
        const float spanY = std::max(6.0f, maxY - minY);
        const float t = wind.time;

        for (auto& p : particles) {
            const float wx = wind.currentX(p.x, p.y);
            const float wy = wind.currentY(p.x, p.y);
            const float bob = std::sin(t * 1.8f + p.phase) * 0.45f;
            const float sink = (type == "ash") ? 0.55f : (type == "pollen" ? -0.15f : 0.08f);

            p.x += (wx * 0.55f + 0.15f) * p.speedScale * dt;
            p.y += (wy * 0.35f + bob + sink) * p.speedScale * dt;

            if (p.x > maxX) p.x -= spanX;
            if (p.x < minX) p.x += spanX;
            if (p.y > maxY) p.y -= spanY;
            if (p.y < minY) p.y += spanY;
        }
    }
};

struct SunState2D {
    std::string preset = "noon";
    float timeOfDay = 12.0f; // 0..24
    bool autoCycle = false;
    float cycleSpeed = 0.25f; // hours per second
    float ambientLight = 1.0f;
    float diskRadius = 1.4f;
    env_detail::RgbColor sunColor = {1.0f, 0.95f, 0.78f, 1.0f};
    env_detail::RgbColor skyTopColor = {0.22f, 0.54f, 0.88f, 1.0f};
    env_detail::RgbColor skyHorizonColor = {0.58f, 0.80f, 0.98f, 1.0f};

    void applyPreset(const std::string& name, float hourOverride = -1.0f, bool cycle = false) {
        const std::string kind = env_detail::toLower(name);
        preset = kind.empty() ? "noon" : kind;
        autoCycle = cycle;

        if (preset == "dawn") timeOfDay = 6.0f;
        else if (preset == "morning") timeOfDay = 9.0f;
        else if (preset == "sunset" || preset == "golden") timeOfDay = 17.8f;
        else if (preset == "dusk") timeOfDay = 19.2f;
        else if (preset == "night") timeOfDay = 23.0f;
        else { preset = "noon"; timeOfDay = 12.5f; }

        if (hourOverride >= 0.0f) {
            timeOfDay = std::fmod(hourOverride, 24.0f);
            if (timeOfDay < 0.0f) timeOfDay += 24.0f;
        }
        recomputeColors();
    }

    void update(float dt) {
        if (autoCycle && dt > 0.0f) {
            timeOfDay = std::fmod(timeOfDay + dt * cycleSpeed, 24.0f);
            recomputeColors();
        }
    }

    float normalizedDayProgress() const {
        return env_detail::clamp01((timeOfDay - 5.5f) / 13.5f);
    }

    void recomputeColors() {
        // Compute daylight factor: 0 at night, 1 at midday
        const float dayAngle = (timeOfDay - 6.0f) / 12.0f * 3.14159265f;
        const float elevation = std::sin(dayAngle);
        ambientLight = env_detail::clamp01(0.22f + std::max(0.0f, elevation) * 0.78f);

        const env_detail::RgbColor nightTop = {0.04f, 0.06f, 0.14f, 1.0f};
        const env_detail::RgbColor nightHor = {0.09f, 0.13f, 0.24f, 1.0f};
        const env_detail::RgbColor dawnTop = {0.26f, 0.28f, 0.56f, 1.0f};
        const env_detail::RgbColor dawnHor = {0.96f, 0.56f, 0.36f, 1.0f};
        const env_detail::RgbColor dayTop = {0.18f, 0.48f, 0.86f, 1.0f};
        const env_detail::RgbColor dayHor = {0.60f, 0.82f, 0.98f, 1.0f};

        if (elevation <= 0.0f) {
            const float nightT = env_detail::clamp01(-elevation * 2.5f);
            skyTopColor = env_detail::lerpRgb(dawnTop, nightTop, nightT);
            skyHorizonColor = env_detail::lerpRgb(dawnHor, nightHor, nightT);
            sunColor = {0.82f, 0.88f, 1.0f, 0.85f}; // Moon glow at night
            diskRadius = 1.05f;
        } else if (elevation < 0.38f) {
            const float t = elevation / 0.38f;
            skyTopColor = env_detail::lerpRgb(dawnTop, dayTop, t);
            skyHorizonColor = env_detail::lerpRgb(dawnHor, dayHor, t);
            sunColor = env_detail::lerpRgb({1.0f, 0.48f, 0.22f, 1.0f}, {1.0f, 0.94f, 0.74f, 1.0f}, t);
            diskRadius = env_detail::lerp(1.75f, 1.35f, t);
        } else {
            skyTopColor = dayTop;
            skyHorizonColor = dayHor;
            sunColor = {1.0f, 0.96f, 0.80f, 1.0f};
            diskRadius = 1.35f;
        }
    }
};

struct LightSource2D {
    std::string name;
    std::string type = "point"; // point, torch, lantern, firefly, moon
    float x = 0.0f;
    float y = 0.0f;
    float radius = 4.0f;
    float intensity = 1.0f;
    float phase = 0.0f;
    env_detail::RgbColor color = {1.0f, 0.82f, 0.45f, 1.0f};
};

struct WaterSpring2D {
    float height = 0.0f;
    float targetHeight = 0.0f;
    float velocity = 0.0f;
};

struct WaterVolume2D {
    std::string name;
    std::string type = "pond"; // pond, calm, river, ocean, swamp, lava, ice
    float x = 0.0f;
    float y = 0.0f; // top surface Y in world units
    float width = 10.0f;
    float height = 3.0f;
    float waveAmp = 0.14f;
    float waveFreq = 1.4f;
    float flowSpeed = 0.0f;
    float tension = 0.025f;
    float damping = 0.03f;
    float spread = 0.22f;
    env_detail::RgbColor surfaceColor = {0.22f, 0.68f, 0.92f, 0.78f};
    env_detail::RgbColor deepColor = {0.07f, 0.28f, 0.52f, 0.92f};
    env_detail::RgbColor foamColor = {0.86f, 0.96f, 1.0f, 0.88f};
    std::vector<WaterSpring2D> springs;

    void init(const std::string& waterName, const std::string& waterType,
              float wx, float wy, float w, float h) {
        name = waterName;
        type = env_detail::toLower(waterType);
        x = wx;
        y = wy;
        width = std::max(0.5f, w);
        height = std::max(0.25f, h);

        if (type == "river" || type == "stream") {
            waveAmp = 0.18f; waveFreq = 2.4f; flowSpeed = 2.8f; tension = 0.03f; damping = 0.03f;
            surfaceColor = {0.20f, 0.72f, 0.92f, 0.76f};
            deepColor = {0.08f, 0.34f, 0.56f, 0.90f};
            foamColor = {0.90f, 0.98f, 1.0f, 0.92f};
        } else if (type == "ocean" || type == "sea") {
            waveAmp = 0.36f; waveFreq = 1.15f; flowSpeed = 1.4f; tension = 0.02f; damping = 0.02f;
            surfaceColor = {0.10f, 0.48f, 0.78f, 0.84f};
            deepColor = {0.03f, 0.16f, 0.38f, 0.95f};
            foamColor = {0.92f, 0.98f, 1.0f, 0.95f};
        } else if (type == "swamp" || type == "marsh") {
            waveAmp = 0.06f; waveFreq = 0.9f; flowSpeed = 0.2f; tension = 0.018f; damping = 0.06f;
            surfaceColor = {0.26f, 0.46f, 0.28f, 0.85f};
            deepColor = {0.11f, 0.21f, 0.13f, 0.95f};
            foamColor = {0.58f, 0.72f, 0.44f, 0.75f};
        } else if (type == "lava" || type == "magma") {
            waveAmp = 0.10f; waveFreq = 0.7f; flowSpeed = 0.45f; tension = 0.015f; damping = 0.08f;
            surfaceColor = {0.98f, 0.46f, 0.10f, 0.95f};
            deepColor = {0.52f, 0.09f, 0.04f, 0.98f};
            foamColor = {1.0f, 0.86f, 0.30f, 0.95f};
        } else if (type == "ice" || type == "frozen") {
            waveAmp = 0.01f; waveFreq = 0.2f; flowSpeed = 0.0f; tension = 0.12f; damping = 0.25f;
            surfaceColor = {0.72f, 0.90f, 0.98f, 0.88f};
            deepColor = {0.36f, 0.64f, 0.84f, 0.94f};
            foamColor = {0.96f, 0.99f, 1.0f, 0.96f};
        } else {
            type = "pond";
            waveAmp = 0.09f; waveFreq = 1.2f; flowSpeed = 0.0f; tension = 0.025f; damping = 0.03f;
            surfaceColor = {0.22f, 0.66f, 0.88f, 0.78f};
            deepColor = {0.07f, 0.26f, 0.48f, 0.92f};
            foamColor = {0.86f, 0.96f, 1.0f, 0.86f};
        }

        const size_t springCount = static_cast<size_t>(std::max(12, std::min(96, static_cast<int>(width * 3.0f))));
        springs.assign(springCount, WaterSpring2D{0.0f, 0.0f, 0.0f});
    }

    void splash(float worldX, float force) {
        if (springs.empty() || worldX < x || worldX > x + width) return;
        const float u = (worldX - x) / std::max(0.001f, width);
        const size_t idx = std::min(springs.size() - 1, static_cast<size_t>(u * static_cast<float>(springs.size() - 1)));
        springs[idx].velocity += force;
        if (idx > 0) springs[idx - 1].velocity += force * 0.55f;
        if (idx + 1 < springs.size()) springs[idx + 1].velocity += force * 0.55f;
    }

    void update(float dt, const WindState2D& wind) {
        if (springs.empty()) return;
        const float windBoost = 1.0f + std::min(2.5f, wind.sampleSpeed(x + width * 0.5f, y) * 0.18f);
        const float time = wind.time;

        for (size_t i = 0; i < springs.size(); ++i) {
            const float u = static_cast<float>(i) / static_cast<float>(springs.size() - 1);
            const float worldX = x + u * width;
            const float ambientWave = std::sin(worldX * waveFreq - time * (2.2f + flowSpeed) * windBoost) * waveAmp * windBoost
                                    + std::sin(worldX * (waveFreq * 2.1f) + time * 1.4f) * (waveAmp * 0.35f);
            springs[i].targetHeight = ambientWave;

            const float disp = springs[i].height - springs[i].targetHeight;
            const float accel = -tension * disp - damping * springs[i].velocity;
            springs[i].velocity += accel * std::min(2.0f, dt * 60.0f);
            springs[i].height += springs[i].velocity * std::min(2.0f, dt * 60.0f);
        }

        std::vector<float> leftDeltas(springs.size(), 0.0f);
        std::vector<float> rightDeltas(springs.size(), 0.0f);
        for (int pass = 0; pass < 2; ++pass) {
            for (size_t i = 0; i < springs.size(); ++i) {
                if (i > 0) {
                    leftDeltas[i] = spread * (springs[i].height - springs[i - 1].height);
                    springs[i - 1].velocity += leftDeltas[i];
                }
                if (i + 1 < springs.size()) {
                    rightDeltas[i] = spread * (springs[i].height - springs[i + 1].height);
                    springs[i + 1].velocity += rightDeltas[i];
                }
            }
            for (size_t i = 0; i < springs.size(); ++i) {
                if (i > 0) springs[i - 1].height += leftDeltas[i];
                if (i + 1 < springs.size()) springs[i + 1].height += rightDeltas[i];
            }
        }
    }
};

struct TreeObject2D {
    std::string name;
    std::string type = "oak"; // oak, pine, palm, willow, birch, cherry, dead
    float x = 0.0f;
    float y = 0.0f; // ground base Y in world units (grows upward: y - height)
    float scale = 1.0f;
    float swayAngle = 0.0f;
    float phase = 0.0f;
    float stiffness = 1.0f;
    env_detail::RgbColor trunkColor = {0.42f, 0.27f, 0.16f, 1.0f};
    env_detail::RgbColor canopyColor = {0.18f, 0.56f, 0.26f, 1.0f};
    env_detail::RgbColor highlightColor = {0.32f, 0.74f, 0.36f, 1.0f};

    void init(const std::string& treeName, const std::string& treeType,
              float wx, float wy, float sc, uint32_t seed) {
        name = treeName;
        type = env_detail::toLower(treeType);
        x = wx;
        y = wy;
        scale = std::max(0.25f, sc);
        phase = env_detail::hash01(seed) * 6.28318f;

        if (type == "pine" || type == "spruce") {
            stiffness = 1.35f;
            trunkColor = {0.34f, 0.22f, 0.14f, 1.0f};
            canopyColor = {0.10f, 0.38f, 0.22f, 1.0f};
            highlightColor = {0.18f, 0.52f, 0.30f, 1.0f};
        } else if (type == "palm") {
            stiffness = 0.65f;
            trunkColor = {0.54f, 0.39f, 0.24f, 1.0f};
            canopyColor = {0.24f, 0.66f, 0.26f, 1.0f};
            highlightColor = {0.42f, 0.80f, 0.34f, 1.0f};
        } else if (type == "willow") {
            stiffness = 0.75f;
            trunkColor = {0.38f, 0.28f, 0.18f, 1.0f};
            canopyColor = {0.28f, 0.62f, 0.32f, 1.0f};
            highlightColor = {0.46f, 0.76f, 0.42f, 1.0f};
        } else if (type == "birch") {
            stiffness = 0.90f;
            trunkColor = {0.88f, 0.86f, 0.82f, 1.0f};
            canopyColor = {0.34f, 0.68f, 0.28f, 1.0f};
            highlightColor = {0.56f, 0.84f, 0.36f, 1.0f};
        } else if (type == "cherry" || type == "sakura") {
            stiffness = 0.95f;
            trunkColor = {0.34f, 0.21f, 0.18f, 1.0f};
            canopyColor = {0.92f, 0.54f, 0.70f, 1.0f};
            highlightColor = {0.99f, 0.76f, 0.86f, 1.0f};
        } else if (type == "dead" || type == "dry") {
            stiffness = 1.65f;
            trunkColor = {0.32f, 0.28f, 0.25f, 1.0f};
            canopyColor = {0.32f, 0.28f, 0.25f, 0.0f};
            highlightColor = {0.42f, 0.38f, 0.34f, 0.0f};
        } else {
            type = "oak";
            stiffness = 1.0f;
            trunkColor = {0.42f, 0.27f, 0.16f, 1.0f};
            canopyColor = {0.18f, 0.56f, 0.26f, 1.0f};
            highlightColor = {0.32f, 0.74f, 0.36f, 1.0f};
        }
    }

    void update(float dt, const WindState2D& wind) {
        const float wx = wind.currentX(x, y);
        const float target = (wx * 0.065f + std::sin(wind.time * 2.1f + phase) * (0.025f + std::abs(wx) * 0.012f)) / stiffness;
        const float clamped = std::max(-0.45f, std::min(0.45f, target));
        swayAngle = env_detail::lerp(swayAngle, clamped, env_detail::clamp01(dt * 6.0f));
    }
};

// Unity-style instanced grass patch: lightweight blades with growth (0..1), wind bend, and trample recovery
struct GrassBlade2D {
    float offsetX = 0.0f;
    float height = 0.55f;
    float phase = 0.0f;
    float trampleBend = 0.0f;
    float trampleFlatten = 0.0f;
    float colorJitter = 0.0f;
};

struct GrassPatch2D {
    std::string name;
    std::string type = "meadow"; // meadow, tall, wheat, fern, savanna, reed, moss
    float x = 0.0f;
    float y = 0.0f;
    float width = 6.0f;
    float growth = 1.0f;      // 0..1 (like Unity detail scale/growth)
    float growRate = 0.08f;   // growth per second toward 1.0
    float stiffness = 1.0f;
    float bladeWidth = 0.09f;
    env_detail::RgbColor baseColor = {0.14f, 0.44f, 0.18f, 1.0f};
    env_detail::RgbColor tipColor = {0.44f, 0.80f, 0.30f, 1.0f};
    std::vector<GrassBlade2D> blades;

    void init(const std::string& patchName, const std::string& grassType,
              float wx, float wy, float w, float density, uint32_t seed) {
        name = patchName;
        type = env_detail::toLower(grassType);
        x = wx;
        y = wy;
        width = std::max(0.5f, w);

        float minH = 0.35f, maxH = 0.70f;
        if (type == "tall") {
            minH = 0.70f; maxH = 1.35f; stiffness = 0.75f; bladeWidth = 0.10f;
            baseColor = {0.12f, 0.40f, 0.16f, 1.0f}; tipColor = {0.42f, 0.78f, 0.28f, 1.0f};
        } else if (type == "wheat" || type == "grain") {
            minH = 0.75f; maxH = 1.25f; stiffness = 0.70f; bladeWidth = 0.09f;
            baseColor = {0.56f, 0.48f, 0.16f, 1.0f}; tipColor = {0.94f, 0.82f, 0.32f, 1.0f};
        } else if (type == "fern") {
            minH = 0.45f; maxH = 0.85f; stiffness = 0.90f; bladeWidth = 0.16f;
            baseColor = {0.10f, 0.36f, 0.18f, 1.0f}; tipColor = {0.28f, 0.68f, 0.34f, 1.0f};
        } else if (type == "savanna" || type == "dry") {
            minH = 0.50f; maxH = 1.05f; stiffness = 0.85f; bladeWidth = 0.09f;
            baseColor = {0.48f, 0.42f, 0.18f, 1.0f}; tipColor = {0.82f, 0.72f, 0.32f, 1.0f};
        } else if (type == "reed" || type == "cattail") {
            minH = 0.90f; maxH = 1.65f; stiffness = 0.65f; bladeWidth = 0.10f;
            baseColor = {0.16f, 0.42f, 0.22f, 1.0f}; tipColor = {0.54f, 0.70f, 0.34f, 1.0f};
        } else if (type == "moss") {
            minH = 0.14f; maxH = 0.28f; stiffness = 1.6f; bladeWidth = 0.15f;
            baseColor = {0.14f, 0.38f, 0.18f, 1.0f}; tipColor = {0.34f, 0.68f, 0.32f, 1.0f};
        } else {
            type = "meadow";
            minH = 0.35f; maxH = 0.72f; stiffness = 1.0f; bladeWidth = 0.09f;
            baseColor = {0.14f, 0.44f, 0.18f, 1.0f}; tipColor = {0.44f, 0.80f, 0.30f, 1.0f};
        }

        const float clampedDensity = std::max(1.0f, std::min(30.0f, density));
        const size_t count = static_cast<size_t>(std::max(4, std::min(360, static_cast<int>(width * clampedDensity))));
        blades.resize(count);
        for (size_t i = 0; i < count; ++i) {
            const uint32_t s = seed + static_cast<uint32_t>(i * 733 + 17);
            blades[i].offsetX = (static_cast<float>(i) + env_detail::hash01(s) * 0.8f) / static_cast<float>(count) * width;
            blades[i].height = env_detail::lerp(minH, maxH, env_detail::hash01(s + 1));
            blades[i].phase = env_detail::hash01(s + 2) * 6.28318f;
            blades[i].colorJitter = env_detail::hash01(s + 3) * 0.22f - 0.11f;
        }
    }

    void trample(float worldX, float worldY, float radius) {
        if (radius <= 0.0f || std::abs(worldY - y) > radius * 1.6f) return;
        for (auto& b : blades) {
            const float bx = x + b.offsetX;
            const float dx = bx - worldX;
            const float dist = std::abs(dx);
            if (dist < radius) {
                const float strength = 1.0f - (dist / radius);
                const float dir = (dx >= 0.0f) ? 1.0f : -1.0f;
                b.trampleBend = dir * std::max(std::abs(b.trampleBend), strength * 0.9f);
                b.trampleFlatten = std::max(b.trampleFlatten, strength * 0.55f);
            }
        }
    }

    void update(float dt) {
        if (growRate > 0.0f && growth < 1.0f) {
            growth = std::min(1.0f, growth + growRate * dt);
        }
        const float recover = env_detail::clamp01(dt * 3.5f);
        for (auto& b : blades) {
            b.trampleBend = env_detail::lerp(b.trampleBend, 0.0f, recover);
            b.trampleFlatten = env_detail::lerp(b.trampleFlatten, 0.0f, recover);
        }
    }
};

class EnvironmentSystem2D {
public:
    WindState2D wind;
    AirState2D air;
    SunState2D sun;
    std::vector<LightSource2D> lights;
    std::vector<WaterVolume2D> waters;
    std::vector<TreeObject2D> trees;
    std::vector<GrassPatch2D> grassPatches;

    EnvironmentSystem2D() {
        wind.applyPreset("breeze");
        air.applyPreset("clear");
        sun.applyPreset("noon");
    }

    void update(float dt) {
        if (!std::isfinite(dt) || dt <= 0.0f) return;
        wind.update(dt);
        sun.update(dt);
        air.update(dt, wind, -2.0f, 28.0f, -1.0f, 18.0f);
        for (auto& water : waters) water.update(dt, wind);
        for (auto& tree : trees) tree.update(dt, wind);
        for (auto& patch : grassPatches) patch.update(dt);
    }

    void setWind(const std::string& type, float speed = -1.0f, float angleDeg = 0.0f) {
        wind.applyPreset(type, speed, angleDeg);
    }

    void setAir(const std::string& type, float density = -1.0f, float intensity = -1.0f) {
        air.applyPreset(type, density, intensity);
    }

    void setSun(const std::string& preset, float timeOfDay = -1.0f, bool autoCycle = false) {
        sun.applyPreset(preset, timeOfDay, autoCycle);
    }

    void addLight(const std::string& name, const std::string& type, float x, float y, float radius, const std::string& color) {
        LightSource2D light;
        light.name = name;
        light.type = env_detail::toLower(type);
        light.x = x;
        light.y = y;
        light.radius = std::max(0.25f, radius);
        light.phase = env_detail::hash01(static_cast<uint32_t>(lights.size() * 313 + 7)) * 6.28318f;
        env_detail::RgbColor fallback = {1.0f, 0.82f, 0.45f, 1.0f};
        if (light.type == "torch" || light.type == "fire") fallback = {1.0f, 0.56f, 0.18f, 1.0f};
        else if (light.type == "firefly") fallback = {0.72f, 1.0f, 0.36f, 1.0f};
        else if (light.type == "moon") fallback = {0.72f, 0.84f, 1.0f, 1.0f};
        light.color = env_detail::parseColorOr(color, fallback);
        lights.push_back(std::move(light));
    }

    void addWater(const std::string& name, const std::string& type, float x, float y, float width, float height) {
        WaterVolume2D water;
        water.init(name, type, x, y, width, height);
        waters.push_back(std::move(water));
    }

    void splashWater(float worldX, float force) {
        for (auto& water : waters) {
            water.splash(worldX, force);
        }
    }

    void addTree(const std::string& name, const std::string& type, float x, float y, float scale) {
        TreeObject2D tree;
        tree.init(name, type, x, y, scale, static_cast<uint32_t>(trees.size() * 619 + 41));
        trees.push_back(std::move(tree));
    }

    void addGrass(const std::string& name, const std::string& type, float x, float y, float width, float density) {
        GrassPatch2D patch;
        patch.init(name, type, x, y, width, density, static_cast<uint32_t>(grassPatches.size() * 911 + 53));
        grassPatches.push_back(std::move(patch));
    }

    void setGrassGrowth(float growth, float growRate) {
        const float g = env_detail::clamp01(growth);
        for (auto& patch : grassPatches) {
            patch.growth = g;
            patch.growRate = std::max(0.0f, growRate);
        }
    }

    void trampleGrass(float worldX, float worldY, float radius) {
        for (auto& patch : grassPatches) {
            patch.trample(worldX, worldY, radius);
        }
    }
};

} // namespace game
} // namespace zenith

#endif // ZENITH_ENVIRONMENT_H
