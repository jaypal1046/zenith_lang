#ifndef ZENITH_LOCOMOTION3D_H
#define ZENITH_LOCOMOTION3D_H

#include <algorithm>
#include <cmath>

namespace zenith {
enum class LocomotionState3D { Idle, Walk, Run, Airborne, Driving };
struct LocomotionPose3D {
    float bob=0, lean=0, leftHip=0, rightHip=0, leftKnee=0, rightKnee=0;
    float leftArm=0, rightArm=0;
};

// shortcut: procedural rigid-joint poses, replace clip sampling when importing skinned animation assets.
class Locomotion3D {
    float phase_=0, blend_=0, run_=0, time_=0;
public:
    LocomotionState3D state = LocomotionState3D::Idle;

    void update(float dt, float horizontalDistance, bool grounded, bool driving) {
        if (!std::isfinite(dt) || !std::isfinite(horizontalDistance) || dt<=0 || horizontalDistance<0) return;
        time_+=dt;
        if (driving) {state=LocomotionState3D::Driving;blend_=0;phase_=0;return;}
        const float speed=horizontalDistance/dt;
        state=!grounded ? LocomotionState3D::Airborne : speed<0.15f ? LocomotionState3D::Idle :
              speed<6 ? LocomotionState3D::Walk : LocomotionState3D::Run;
        const float response=1-std::exp(-dt*14);
        const bool moving=grounded && speed>=0.15f;
        blend_+=((moving ? 1.0f : 0.0f)-blend_)*response;
        run_+=(std::clamp((speed-4)/4,0.0f,1.0f)-run_)*response;
        if (moving) phase_=std::fmod(phase_+horizontalDistance*3.3f,6.2831853f);
    }

    LocomotionPose3D pose(bool aiming=false) const {
        if (state==LocomotionState3D::Driving) return {};
        LocomotionPose3D p;
        if (state==LocomotionState3D::Airborne) {
            p.leftHip=15;p.rightHip=-12;p.leftKnee=35;p.rightKnee=20;p.lean=5;
        } else {
            const float wave=std::sin(phase_),amplitude=(25+20*run_)*blend_;
            p.leftHip=wave*amplitude;p.rightHip=-p.leftHip;
            p.leftKnee=std::max(0.0f,-wave)*35*blend_;p.rightKnee=std::max(0.0f,wave)*35*blend_;
            p.bob=std::fabs(std::cos(phase_))*0.035f*blend_+std::sin(time_*2)*0.008f*(1-blend_);
            p.lean=run_*8*blend_;
        }
        p.leftArm=aiming ? 65 : -p.leftHip*0.7f;
        p.rightArm=aiming ? 75 : -p.rightHip*0.7f;
        return p;
    }
};
} // namespace zenith
#endif
