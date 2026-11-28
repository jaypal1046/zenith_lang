#ifndef ZENITH_EVENT_H
#define ZENITH_EVENT_H

#include <unordered_map>
#include <vector>
#include <memory>
#include <typeindex>
#include <functional>
#include <iostream>
#include <utility>

namespace zenith {

class IEvent {
public:
    virtual ~IEvent() = default;
};

class EventBus {
private:
    using EventCallback = std::function<void(const IEvent&)>;
    std::unordered_map<std::type_index, std::vector<EventCallback>> m_listeners;

public:
    EventBus() = default;

    template <typename EventType, typename Func>
    void subscribe(Func callback) {
        std::type_index typeIdx(typeid(EventType));
        auto listener = std::make_shared<Func>(std::move(callback));
        m_listeners[typeIdx].push_back([listener](const IEvent& event) {
            (*listener)(static_cast<const EventType&>(event));
        });
    }

    template <typename EventType>
    void publish(const EventType& event) {
        std::type_index typeIdx(typeid(EventType));
        auto it = m_listeners.find(typeIdx);
        if (it != m_listeners.end()) {
            const auto callbacks = it->second;
            for (const auto& callback : callbacks) {
                callback(event);
            }
        }
    }

    void clear() {
        m_listeners.clear();
    }
};

} // namespace zenith

#endif // ZENITH_EVENT_H
