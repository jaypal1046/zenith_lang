#ifndef ZENITH_ANIMATION3D_H
#define ZENITH_ANIMATION3D_H

#include "../zenith_mesh_data.h"
#include "../zenith_physics.h"
#include <memory>

namespace zenith {
namespace animation3d {
using physics::Vec3;

inline constexpr size_t maxBones = 256;
inline constexpr size_t maxRecords = 1000000;

struct Rotation {
    float w = 1.0f;
    Vec3 axis;

    Rotation operator*(const Rotation& other) const {
        return {w * other.w - Vec3::dot(axis, other.axis),
                other.axis * w + axis * other.w + Vec3::cross(axis, other.axis)};
    }

    Vec3 rotate(Vec3 value) const {
        const auto twiceCross = Vec3::cross(axis, value) * 2.0f;
        return value + twiceCross * w + Vec3::cross(axis, twiceCross);
    }

    static Rotation fromDegrees(Vec3 degrees) {
        constexpr float halfRadians = 3.14159265358979323846f / 360.0f;
        const Vec3 angle = degrees * halfRadians;
        return Rotation{std::cos(angle.z), {0, 0, std::sin(angle.z)}} *
               Rotation{std::cos(angle.y), {0, std::sin(angle.y), 0}} *
               Rotation{std::cos(angle.x), {std::sin(angle.x), 0, 0}};
    }

    static Rotation blend(const Rotation& a, const Rotation& b, float t) {
        const float sign = a.w * b.w + Vec3::dot(a.axis, b.axis) < 0.0f ? -1.0f : 1.0f;
        Rotation result{a.w * (1 - t) + b.w * (t * sign), a.axis * (1 - t) + b.axis * (t * sign)};
        const float length = std::sqrt(result.w * result.w + result.axis.lengthSquared());
        return {result.w / length, result.axis / length};
    }
};

struct Pose {
    Vec3 translation;
    Rotation rotation;

    static Pose blend(const Pose& a, const Pose& b, float t) {
        return {a.translation + (b.translation - a.translation) * t, Rotation::blend(a.rotation, b.rotation, t)};
    }
};

struct Key { float time; Pose pose; };
struct Clip { std::string name; float duration; std::vector<std::vector<Key>> tracks; };
struct Bone { int parent; Vec3 localBind; Vec3 worldBind; std::string name; };
struct Influence { size_t bone = 0; float weight = 0.0f; };

struct Rig {
    MeshData bindMesh;
    std::vector<Bone> bones;
    std::vector<std::array<Influence, 4>> weights;
    std::vector<Clip> clips;
};

inline std::shared_ptr<const Rig> load(std::istream& input, const MeshData& geometry, std::string& error) {
    error.clear();
    auto rig = std::make_shared<Rig>();
    rig->weights.resize(geometry.vertices.size());
    size_t nextVertex = 0;
    size_t lineNumber = 0;
    bool inClip = false;
    std::string line;
    auto fail = [&](const char* reason) -> std::shared_ptr<const Rig> {
        error = "line " + std::to_string(lineNumber) + ": " + reason;
        return {};
    };
    auto valid = [](Vec3 v) {
        return std::fabs(v.x) <= 1000000 && std::fabs(v.y) <= 1000000 && std::fabs(v.z) <= 1000000;
    };
    while (std::getline(input, line)) {
        if (++lineNumber > maxRecords || line.size() > 1024) return fail("animation file exceeds limits");
        auto comment = line.find('#');
        if (comment != std::string::npos) line.erase(comment);
        std::istringstream record(line);
        std::string kind;
        if (!(record >> kind)) continue;
        if (kind == "bone" && !inClip && rig->clips.empty() && nextVertex == 0) {
            int parent;
            Vec3 bind;
            if (!(record >> parent >> bind.x >> bind.y >> bind.z) || !valid(bind) ||
                rig->bones.size() >= maxBones || (rig->bones.empty() ? parent != -1 : parent < 0) ||
                parent >= static_cast<int>(rig->bones.size())) return fail("invalid bone or parent index");
            std::string name;
            if (record >> name && std::any_of(rig->bones.begin(), rig->bones.end(), [&](const Bone& bone) {
                return bone.name == name;
            })) return fail("duplicate bone name");
            rig->bones.push_back({parent, bind, parent < 0 ? bind : rig->bones[parent].worldBind + bind, std::move(name)});
        } else if (kind == "weight" && !inClip && rig->clips.empty()) {
            size_t count, influences;
            if (!(record >> count >> influences) || count == 0 || count > rig->weights.size() - nextVertex ||
                influences == 0 || influences > 4) return fail("invalid vertex or influence count");
            std::array<Influence, 4> weights{};
            float sum = 0;
            for (size_t i = 0; i < influences; ++i) {
                auto& w = weights[i];
                if (!(record >> w.bone >> w.weight) || w.bone >= rig->bones.size() ||
                    !(w.weight > 0 && w.weight <= 1)) return fail("invalid bone weight");
                sum += w.weight;
            }
            if (std::fabs(sum - 1.0f) > 0.001f) return fail("weights must sum to one");
            for (auto& w : weights) w.weight /= sum;
            std::fill_n(rig->weights.begin() + nextVertex, count, weights);
            nextVertex += count;
        } else if (kind == "clip" && !inClip) {
            Clip clip;
            if (!(record >> clip.name >> clip.duration) || !(clip.duration > 0 && clip.duration <= 3600) ||
                rig->bones.empty() || rig->clips.size() >= 64 ||
                std::any_of(rig->clips.begin(), rig->clips.end(), [&](const Clip& c) { return c.name == clip.name; })) {
                return fail("invalid or duplicate clip");
            }
            clip.tracks.resize(rig->bones.size());
            rig->clips.push_back(std::move(clip));
            inClip = true;
        } else if (kind == "key" && inClip) {
            size_t bone;
            float time;
            Vec3 offset, degrees;
            auto& clip = rig->clips.back();
            if (!(record >> bone >> time >> offset.x >> offset.y >> offset.z >> degrees.x >> degrees.y >> degrees.z) ||
                bone >= rig->bones.size() || !(time >= 0 && time <= clip.duration) || !valid(offset) || !valid(degrees)) {
                return fail("invalid keyframe");
            }
            auto& track = clip.tracks[bone];
            if (!track.empty() && track.back().time >= time) return fail("keyframe times must increase within each bone");
            track.push_back({time, {rig->bones[bone].localBind + offset, Rotation::fromDegrees(degrees)}});
        } else if (kind == "end" && inClip) {
            if (std::all_of(rig->clips.back().tracks.begin(), rig->clips.back().tracks.end(),
                            [](const auto& track) { return track.empty(); })) return fail("clip has no keyframes");
            inClip = false;
        } else return fail("unexpected animation record");
        std::string extra;
        if (record >> extra) return fail("extra field");
    }
    if (input.bad()) return fail("read failed");
    if (inClip || rig->clips.empty() || nextVertex == 0 || nextVertex != geometry.vertices.size()) {
        return fail("missing clip, unterminated clip, or vertex weights do not cover the mesh");
    }
    rig->bindMesh = geometry;
    return rig;
}

class Animator {
    std::shared_ptr<const Rig> rig_;
    MeshData output_;
    std::vector<Pose> local_, world_, blendFrom_;
    const Clip* clip_ = nullptr;
    double time_ = 0, blendTime_ = 0;
    float blendDuration_ = 0;
    bool loop_ = false;

    void evaluate(size_t previewBone = static_cast<size_t>(-1), Vec3 previewDegrees = {}) {
        const float blend = blendDuration_ > 0 ? std::min(1.0, blendTime_ / blendDuration_) : 1.0;
        for (size_t i = 0; i < rig_->bones.size(); ++i) {
            const Bone& bone = rig_->bones[i];
            Pose target{bone.localBind, {}};
            if (clip_ && !clip_->tracks[i].empty()) {
                const auto& track = clip_->tracks[i];
                auto next = std::upper_bound(track.begin(), track.end(), time_,
                                             [](double time, const Key& key) { return time < key.time; });
                if (next == track.begin()) target = next->pose;
                else if (next == track.end()) target = track.back().pose;
                else target = Pose::blend((next - 1)->pose, next->pose,
                                          (time_ - (next - 1)->time) / (next->time - (next - 1)->time));
            }
            local_[i] = blend < 1 ? Pose::blend(blendFrom_[i], target, blend) : target;
            world_[i] = local_[i];
            if (i == previewBone) world_[i].rotation = world_[i].rotation * Rotation::fromDegrees(previewDegrees);
            if (bone.parent >= 0) {
                const Pose& parent = world_[bone.parent];
                world_[i] = {parent.translation + parent.rotation.rotate(local_[i].translation),
                             parent.rotation * world_[i].rotation};
            }
        }
        for (size_t i = 0; i < output_.vertices.size(); ++i) {
            const auto& source = rig_->bindMesh.vertices[i];
            Vec3 position, normal;
            for (const auto& w : rig_->weights[i]) {
                if (w.weight == 0) break;
                const Pose& joint = world_[w.bone];
                const Vec3 relative = Vec3{source.x, source.y, source.z} - rig_->bones[w.bone].worldBind;
                position += (joint.translation + joint.rotation.rotate(relative)) * w.weight;
                normal += joint.rotation.rotate({source.nx, source.ny, source.nz}) * w.weight;
            }
            normal = normal.lengthSquared() > 0.000001f ? normal.normalized() : Vec3{source.nx, source.ny, source.nz};
            output_.vertices[i] = {position.x, position.y, position.z, source.u, source.v, normal.x, normal.y, normal.z};
        }
    }

public:
    explicit Animator(std::shared_ptr<const Rig> rig)
        : rig_(std::move(rig)), output_(rig_->bindMesh), local_(rig_->bones.size()), world_(local_.size()) {
        for (size_t i = 0; i < local_.size(); ++i) {
            local_[i].translation = rig_->bones[i].localBind;
            world_[i].translation = rig_->bones[i].worldBind;
        }
    }

    bool play(const std::string& name, bool loop, float blendSeconds) {
        if (!std::isfinite(blendSeconds) || blendSeconds < 0) return false;
        auto clip = std::find_if(rig_->clips.begin(), rig_->clips.end(), [&](const Clip& c) { return c.name == name; });
        if (clip == rig_->clips.end()) return false;
        if (blendSeconds > 0) blendFrom_ = local_;
        clip_ = &*clip;
        loop_ = loop;
        time_ = blendTime_ = 0;
        blendDuration_ = blendSeconds;
        evaluate();
        return true;
    }

    void update(float dt) {
        if (!clip_ || !std::isfinite(dt) || dt <= 0 ||
            (!loop_ && time_ >= clip_->duration && blendTime_ >= blendDuration_)) return;
        time_ = loop_ ? std::fmod(time_ + dt, clip_->duration) : std::min<double>(time_ + dt, clip_->duration);
        blendTime_ = std::min<double>(blendTime_ + dt, blendDuration_);
        evaluate();
    }

    const MeshData& geometry() const { return output_; }
    const std::shared_ptr<const Rig>& rig() const { return rig_; }
    const std::vector<Pose>& modelPose() const { return world_; }
    const Clip* currentClip() const { return clip_; }
    double clipTime() const { return time_; }
    double blendProgress() const { return blendDuration_ > 0 ? blendTime_ / blendDuration_ : 1.0; }

    // Use on a separate preview animator so edits never affect gameplay playback.
    bool preview(const Clip* clip, double seconds, size_t joint, Vec3 degrees) {
        if (!std::isfinite(seconds) || !std::isfinite(degrees.lengthSquared())) return false;
        if (clip && std::none_of(rig_->clips.begin(), rig_->clips.end(), [clip](const Clip& candidate) {
            return &candidate == clip;
        })) return false;
        clip_ = clip;
        time_ = clip ? std::clamp(seconds, 0.0, static_cast<double>(clip->duration)) : 0.0;
        blendDuration_ = 0;
        loop_ = false;
        evaluate(joint, degrees);
        return true;
    }
    bool playing() const { return clip_ && (loop_ || time_ < clip_->duration || blendTime_ < blendDuration_); }
};
} // namespace animation3d
} // namespace zenith
#endif
