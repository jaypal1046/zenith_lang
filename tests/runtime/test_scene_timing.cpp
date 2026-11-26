#include "zenith/game/zenith_scene.h"
#include <cassert>
#include <iostream>
#include <limits>

struct TimingScene : zenith::game::Scene {
    int steps=0, posts=0;
    bool pauseOnStep=false, changeStep=false;
    TimingScene() {autoSimulatePhysics=false;fixedDeltaTime=0.01f;}
    void onFixedUpdate(float dt) override {
        assert(std::isfinite(dt) && dt>0);
        ++steps;
        if(pauseOnStep) setPaused(true);
        if(changeStep) fixedDeltaTime=0;
    }
    void onPostPhysics(float) override {++posts;}
};

int main() {
    const float nan=std::numeric_limits<float>::quiet_NaN();
    const float inf=std::numeric_limits<float>::infinity();
    TimingScene normal;
    normal.updateFrame(0.006f);normal.updateFrame(0.004f);
    assert(normal.steps==1 && normal.accumulatedTime()>=0);
    for(float dt:{nan,inf,-inf,-1.0f}) {
        normal.updateFrame(dt);
        assert(normal.frameDelta()==0 && normal.lastSubstepCount()==0);
        normal.simulateFixedStep(dt);
    }
    assert(normal.steps==1);
    normal.updateFrame(0.01f);assert(normal.steps==2);

    TimingScene stalled;
    stalled.maxFixedStepsPerFrame=3;stalled.updateFrame(10);
    assert(stalled.frameDelta()==0.25f && stalled.steps==3 && stalled.framesWithDroppedSteps()==1);
    assert(stalled.accumulatedTime()>=0 && stalled.accumulatedTime()<0.01f);
    assert(stalled.interpolationAlpha()>=0 && stalled.interpolationAlpha()<1);

    TimingScene paused;
    paused.pauseOnStep=true;paused.updateFrame(0.05f);
    assert(paused.steps==1 && paused.posts==1);
    const float remainder=paused.accumulatedTime();
    paused.updateFrame(0.2f);assert(paused.steps==1 && paused.accumulatedTime()==remainder);
    paused.pauseOnStep=false;paused.setPaused(false);paused.updateFrame(0);
    assert(paused.steps==5);

    TimingScene changed;
    changed.changeStep=true;changed.updateFrame(0.03f);
    assert(changed.steps==3 && changed.accumulatedTime()>=0);
    changed.updateFrame(0.1f);assert(changed.steps==3 && changed.interpolationAlpha()==0);
    for(float invalid:{nan,inf,-1.0f,0.0f}) {
        TimingScene scene;scene.fixedDeltaTime=invalid;scene.updateFrame(0.1f);
        assert(scene.steps==0 && scene.interpolationAlpha()==0);
        scene.fixedDeltaTime=0.01f;scene.maxFrameDelta=invalid;scene.updateFrame(0.1f);
        assert(scene.frameDelta()==0 && scene.steps==0);
    }
    TimingScene disabled;disabled.maxFixedStepsPerFrame=-1;disabled.updateFrame(0.1f);
    assert(disabled.steps==0 && disabled.accumulatedTime()==0);
    TimingScene tiny;tiny.fixedDeltaTime=0.0000001f;tiny.updateFrame(0);
    assert(tiny.steps==0);
    std::cout<<"PASS: finite timing, fixed-step accumulation, catch-up cap, pause/resume, callback timestep changes, invalid settings\n";
}
