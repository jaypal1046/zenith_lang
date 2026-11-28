#ifndef ZENITH_FOLLOW_CAMERA3D_H
#define ZENITH_FOLLOW_CAMERA3D_H

#include "../zenith_camera3d.h"
#include <algorithm>

namespace zenith {
class FollowCamera3D {
    bool initialized_=false;
    Vector3 focus_{};
    float zoom_=1, distance_=6.5f, obstruction_=6.5f;
public:
    bool firstPerson=false;
    float yaw=0, pitch=0.20f;
    float sensitivity=0.0025f;

    void adjustSensitivity(int steps) {sensitivity=std::clamp(sensitivity+steps*0.00025f,0.0005f,0.006f);}

    void orbit(float dx,float dy) {
        yaw=std::remainder(yaw+dx*sensitivity,6.2831853f);
        pitch=std::clamp(pitch+dy*sensitivity,firstPerson ? -1.35f : -0.08f,firstPerson ? 1.35f : 1.05f);
    }
    void zoom(float steps) { zoom_=std::clamp(zoom_-steps*0.1f,0.55f,1.7f); }
    void recenter(float heading) { yaw=std::remainder(heading,6.2831853f);pitch=firstPerson ? 0 : 0.28f; }

    void toggleView() {firstPerson=!firstPerson;pitch=std::clamp(pitch,firstPerson ? -1.35f : -0.08f,firstPerson ? 1.35f : 1.05f);}

    Camera3D follow(Vector3 subject,float heading,bool driving,float speed,float dt) {
        dt=std::clamp(dt,0.0f,0.1f);
        if(firstPerson) {
            Camera3D camera;
            camera.position={subject.x,subject.y+(driving ? 0.55f : 1.05f),subject.z};
            camera.target={camera.position.x+std::sin(yaw)*std::cos(pitch)*10,
                           camera.position.y-std::sin(pitch)*10,
                           camera.position.z-std::cos(yaw)*std::cos(pitch)*10};
            camera.fovy=std::clamp(75*zoom_,45.0f,95.0f);
            return camera;
        }
        const float response=1-std::exp(-dt*9);
        Vector3 desired{subject.x,subject.y+(driving ? 0.35f : 0.85f),subject.z};
        desired.x+=std::cos(yaw)*0.55f;desired.z+=std::sin(yaw)*0.55f;
        if(!initialized_) {focus_=desired;distance_=(driving ? 9.5f : 6.5f)*zoom_;obstruction_=distance_;initialized_=true;}
        // Keep the focus outside buildings when rounding corners; smooth height and boom distance.
        focus_.x=desired.x;focus_.z=desired.z;focus_.y+=(desired.y-focus_.y)*response;
        yaw=std::remainder(yaw,6.2831853f);
        distance_+=((driving ? 9.5f : 6.5f)*zoom_-distance_)*response;
        const float horizontal=std::cos(pitch)*distance_;
        Camera3D camera;
        camera.target=focus_;
        camera.position={focus_.x-std::sin(yaw)*horizontal,std::max(0.4f,focus_.y+std::sin(pitch)*distance_),focus_.z+std::cos(yaw)*horizontal};
        camera.fovy=62;
        return camera;
    }

    void avoidObstruction(Camera3D& camera,float safeDistance,float dt) {
        float dx=camera.position.x-camera.target.x,dy=camera.position.y-camera.target.y,dz=camera.position.z-camera.target.z;
        float length=std::hypot(dx,dy,dz);
        if(length<0.001f) return;
        safeDistance=std::clamp(safeDistance,std::min(0.15f,length),length);
        if(safeDistance<obstruction_) obstruction_=safeDistance;
        else obstruction_+=(safeDistance-obstruction_)*(1-std::exp(-std::clamp(dt,0.0f,0.1f)*5));
        const float scale=std::min(obstruction_,safeDistance)/length;
        camera.position={camera.target.x+dx*scale,camera.target.y+dy*scale,camera.target.z+dz*scale};
    }
};
} // namespace zenith
#endif
