#pragma once

#include "../zenith_animation3d.h"
#include "../zenith_scene.h"
#include <optional>

namespace zenith {

class CharacterPreview3D {
public:
    enum State { Idle, Walk, Run, Airborne, StateCount };
    static constexpr float capsuleHalfHeight = 0.85f;

    float walkSpeed = 2.8f;
    float runSpeed = 5.4f;
    float jumpSpeed = 5.2f;
    float turnResponse = 14.0f;

    explicit CharacterPreview3D(const std::shared_ptr<const animation3d::Rig>& rig)
        : animator_(rig) {
        constexpr const char* names[] = {"idle", "walk", "run", "airborne"};
        for (size_t state = 0; state < clips_.size(); ++state) {
            for (size_t index = 0; index < rig->clips.size(); ++index) {
                if (rig->clips[index].name == names[state]) {
                    clips_[state] = index + 1;
                    break;
                }
            }
        }
        reset();
    }

    void reset() {
        scene_.emplace();
        auto& scene = *scene_;
        auto box = [&](float x, float y, float z, float width, float height, float depth) {
            const auto entity = scene.spawnMesh("Preview boundary", "", "", x, y, z);
            scene.attachBoxCollider3D(entity, width, height, depth, false);
        };
        box(0, -0.5f, 0, 20, 1, 20);
        box(-10.5f, 6, 0, 1, 12, 22);
        box(10.5f, 6, 0, 1, 12, 22);
        box(0, 6, -10.5f, 22, 12, 1);
        box(0, 6, 10.5f, 22, 12, 1);
        player_ = scene.spawnCharacter3D("Preview character", "", "", "", 0, capsuleHalfHeight, 0);
        scene.attachCapsuleCollider3D(player_, 0.32f, capsuleHalfHeight * 2, false);
        auto controller = scene.character3D(player_);
        controller.groundAcceleration = 24.0f;
        controller.groundFriction = 18.0f;
        controller.airAcceleration = 13.0f;
        controller.airControl = 0.45f;
        accumulator_ = 0;
        speed_ = 0;
        state_ = Idle;
        scene.simulateFixedStep(step_);
        applyClip(0);
    }

    void update(float dt, float right, float forward, float cameraYaw, bool sprint, bool jump) {
        if (!std::isfinite(dt) || dt <= 0) return;
        dt = std::min(dt, 0.1f);
        auto& scene = *scene_;
        auto controller = scene.character3D(player_);
        controller.moveSpeed = sprint ? runSpeed : walkSpeed;
        controller.jumpSpeed = jumpSpeed;
        scene.setCharacterMoveRelative3D(player_, right, forward, cameraYaw);
        if (jump) scene.jumpCharacter3D(player_);
        accumulator_ += dt;
        while (accumulator_ >= step_) {
            scene.simulateFixedStep(step_);
            accumulator_ -= step_;
        }
        const float vx = controller.vx, vz = controller.vz;
        speed_ = std::hypot(vx, vz);
        if (speed_ > 0.22f) scene.faceDirection3D(player_, vx, vz, turnResponse, dt);
        const State next = !controller.isGrounded ? Airborne : speed_ <= 0.22f ? Idle :
            speed_ > (walkSpeed + runSpeed) * 0.5f ? Run : Walk;
        if (next != state_) {
            state_ = next;
            applyClip(0.15f);
        }
        animator_.update(dt);
    }

    void cycleClip(State state) {
        clips_[state] = (clips_[state] + 1) % (animator_.rig()->clips.size() + 1);
        if (state == state_) applyClip(0);
    }

    const animation3d::Clip* clip(State state) const {
        const size_t index = clips_[state];
        return index ? &animator_.rig()->clips[index - 1] : nullptr;
    }

    const animation3d::Animator& animator() const { return animator_; }
    State state() const { return state_; }
    float speed() const { return speed_; }
    physics::Vec3 position() const { return pose().position; }
    float yaw() const { return pose().rotation.y; }

private:
    static constexpr float step_ = 1.0f / 120.0f;
    animation3d::Animator animator_;
    std::optional<game::Scene> scene_;
    game::EntityId player_;
    std::array<size_t, StateCount> clips_{};
    State state_ = Idle;
    float speed_ = 0, accumulator_ = 0;

    const game::Transform3D& pose() const { return *scene_->world.getTransform3D(player_); }

    void applyClip(float blend) {
        if (const auto* selected = clip(state_)) {
            animator_.play(selected->name, state_ != Airborne, blend);
        } else {
            animator_.preview(nullptr, 0, static_cast<size_t>(-1), {});
        }
    }
};

} // namespace zenith
