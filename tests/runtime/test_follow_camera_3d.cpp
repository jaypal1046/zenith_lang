#include "zenith/game/zenith_follow_camera3d.h"
#include <cassert>
#include <iostream>

static float boom(const zenith::Camera3D& camera) {
    return std::hypot(camera.position.x-camera.target.x,camera.position.y-camera.target.y,camera.position.z-camera.target.z);
}
int main() {
    using namespace zenith;
    constexpr float dt=1.0f/60;
    FollowCamera3D rig;
    assert(!rig.firstPerson);
    auto initial=rig.follow({0,.55f,0},0,false,0,dt);
    assert(boom(initial)>6 && initial.position.z>6 && initial.position.y>2);
    rig.toggleView();rig.recenter(0);
    auto eye=rig.follow({0,.55f,0},0,false,0,dt);
    assert(eye.position.x==0 && eye.position.z==0 && std::fabs(eye.position.y-1.6f)<0.001f);
    assert(eye.target.z<eye.position.z && eye.target.y==eye.position.y);
    rig.orbit(600,-200);
    eye=rig.follow({2,.55f,3},0,false,0,dt);
    assert(eye.position.x==2 && eye.position.z==3 && eye.target.x>eye.position.x && eye.target.y>eye.position.y);
    const float manualYaw=rig.yaw;
    rig.follow({2,.55f,3},-2,true,10,dt);
    assert(rig.yaw==manualYaw);
    rig.recenter(0);rig.toggleView();rig.recenter(0);
    auto view=rig.follow({0,.55f,0},0,false,0,dt);
    assert(view.position.y>2 && view.position.y<3.5f && std::fabs(boom(view)-6.5f)<0.01f);
    assert(view.target.x>0.4f);
    rig.orbit(1000,-10000);
    assert(rig.pitch>=-0.08f && std::fabs(rig.yaw)<=3.141593f);
    auto low=rig.follow({0,.55f,0},0,false,0,dt);
    assert(low.position.y>=0.4f);
    rig.orbit(0,10000);assert(rig.pitch<=1.05f);
    rig.recenter(3.14159265f);
    assert(std::fabs(rig.yaw-3.14159265f)<0.001f && rig.pitch==0.28f);
    rig.zoom(1000);
    for(int i=0;i<120;++i) view=rig.follow({0,.55f,0},0,false,0,dt);
    assert(boom(view)>3.5f && boom(view)<3.7f);
    rig.avoidObstruction(view,1.2f,dt);
    assert(std::fabs(boom(view)-1.2f)<0.001f);
    view=rig.follow({0,.55f,0},0,false,0,dt);
    rig.avoidObstruction(view,boom(view),dt);
    assert(boom(view)>1.2f && boom(view)<2);
    rig.avoidObstruction(view,0,dt);
    assert(boom(view)>0.14f && std::isfinite(view.position.x));
    FollowCamera3D driving;
    driving.follow({0,.55f,0},0,false,0,dt);
    view=driving.follow({0,.55f,0},3.14159265f,true,10,dt);
    assert(boom(view)>6.5f && boom(view)<7.5f && driving.yaw==0);
    driving.orbit(60,0);
    float angle=driving.yaw;
    for(int i=0;i<30;++i) driving.follow({0,.55f,0},2,true,10,dt);
    assert(driving.yaw==angle);
    Input::updateMouseWheel(1);Input::updateMouseWheel(-0.25f);
    assert(Input::getMouseWheel()==0.75f);
    Input::endFrame();assert(Input::getMouseWheel()==0);
    Input::updateMouseWheel(1);Input::reset();assert(Input::getMouseWheel()==0);
    Input::updateMouseDelta(120,-20);Input::updateMouseDelta(10,5);
    assert(Input::getMouseDeltaX()==130 && Input::getMouseDeltaY()==-15);
    Input::endFrame();assert(Input::getMouseDeltaX()==0 && Input::getMouseDeltaY()==0);
    Input::updateMouseDelta(10,20);Input::reset();assert(Input::getMouseDeltaY()==0);
    FollowCamera3D slow,fast;
    slow.adjustSensitivity(-1000);fast.adjustSensitivity(1000);
    assert(slow.sensitivity==0.0005f && fast.sensitivity==0.006f);
    slow.orbit(100,0);fast.orbit(100,0);
    assert(fast.yaw>slow.yaw*5);
    float unchangedPitch=fast.pitch;
    fast.toggleView();assert(fast.pitch==unchangedPitch);
    std::cout<<"PASS: eye-level first person, vertical look, view toggle, manual driving camera, third-person framing/collision, zoom, recenter, relative input accumulation/reset\n";
}
