#include "zenith/game/zenith_locomotion3d.h"
#include <cassert>
#include <iostream>
#include <limits>

int main() {
    using namespace zenith;
    Locomotion3D motion;
    constexpr float dt=1.0f/60;
    motion.update(dt,0,true,false);
    assert(motion.state==LocomotionState3D::Idle);
    assert(motion.pose().leftHip==0 && motion.pose().rightHip==0);
    float walkMaximum=0,runMaximum=0;
    for(int i=0;i<120;++i) {
        motion.update(dt,5*dt,true,false);
        auto pose=motion.pose();
        assert(motion.state==LocomotionState3D::Walk && std::fabs(pose.leftHip+pose.rightHip)<0.001f);
        walkMaximum=std::max(walkMaximum,std::fabs(pose.leftHip));
    }
    for(int i=0;i<120;++i) {
        motion.update(dt,8*dt,true,false);
        assert(motion.state==LocomotionState3D::Run);
        runMaximum=std::max(runMaximum,std::fabs(motion.pose().leftHip));
    }
    assert(runMaximum>walkMaximum*1.3f);
    for(int i=0;i<60;++i) motion.update(dt,0,true,false);
    assert(motion.state==LocomotionState3D::Idle && std::fabs(motion.pose().leftHip)<0.01f);
    motion.update(dt,dt,false,false);
    assert(motion.state==LocomotionState3D::Airborne && motion.pose().leftKnee>20);
    motion.update(dt,dt,true,true);
    assert(motion.state==LocomotionState3D::Driving && motion.pose().leftHip==0);
    motion.update(dt,0,true,false);
    assert(motion.state==LocomotionState3D::Idle);
    assert(motion.pose(true).rightArm==75);
    motion.update(0,1,true,false);
    motion.update(dt,std::numeric_limits<float>::quiet_NaN(),true,false);
    assert(motion.state==LocomotionState3D::Idle && std::isfinite(motion.pose().bob));
    Locomotion3D sixty,thirty;
    for(int i=0;i<60;++i) sixty.update(dt,5*dt,true,false);
    for(int i=0;i<30;++i) thirty.update(dt*2,10*dt,true,false);
    assert(std::fabs(sixty.pose().leftHip-thirty.pose().leftHip)<0.01f);
    std::cout<<"PASS: idle/walk/run blending, opposite limbs, stopping, airborne, driving, aim, invalid input, frame-rate independence\n";
}
