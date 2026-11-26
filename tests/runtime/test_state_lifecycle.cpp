#include "zenith/game/zenith_state.h"
#include "zenith/game/zenith_event.h"
#include <cassert>
#include <stdexcept>

struct SelfRemovingState : zenith::IGameState {
    zenith::GameStateMachine& machine;
    bool& destroyed;
    bool removeOnRender;
    SelfRemovingState(zenith::GameStateMachine& m,bool& d,bool r):machine(m),destroyed(d),removeOnRender(r) {}
    ~SelfRemovingState() override {destroyed=true;}
    void onUpdate(float) override {
        if(!removeOnRender) {machine.popState();assert(!destroyed);}
    }
    void onRender() override {
        if(removeOnRender) {machine.popState();assert(!destroyed);}
    }
};
struct ThrowingState : zenith::IGameState {
    ThrowingState() {throw std::runtime_error("construction failed");}
    void onUpdate(float) override {}
    void onRender() override {}
};
int main() {
    zenith::GameStateMachine machine;
    bool destroyed=false;
    machine.pushState<SelfRemovingState>(machine,destroyed,false);
    try {machine.changeState<ThrowingState>();assert(false);} catch(const std::runtime_error&) {}
    assert(machine.size()==1 && !destroyed);
    machine.update(0.01f);assert(machine.empty() && destroyed);
    destroyed=false;
    machine.pushState<SelfRemovingState>(machine,destroyed,true);
    machine.render();assert(machine.empty() && destroyed);
    struct Event : zenith::IEvent {};
    zenith::EventBus bus;
    int calls=0;
    bus.subscribe<Event>([&](const Event&) {bus.clear();++calls;});
    bus.subscribe<Event>([&](const Event&) {++calls;});
    bus.publish(Event{});assert(calls==2);
    bus.publish(Event{});assert(calls==2);
    bus.subscribe<Event>([&, count=0](const Event&) mutable {calls=++count;});
    bus.publish(Event{});bus.publish(Event{});assert(calls==2);
}
