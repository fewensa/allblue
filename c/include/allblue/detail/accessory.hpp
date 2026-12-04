#pragma once

#include "discovery.hpp"

namespace allblue::classic {
struct AccessoryEvent {
    bool attached;
    ALLBlueDevice device;
};

class AccessoryWatcher {
    struct Free {
        void operator()(allblue_accessory_watcher* watcher) const noexcept {
            allblue_classic_accessory_free(watcher);
        }
    };
    std::unique_ptr<allblue_accessory_watcher, Free> watcher_;
public:
    explicit AccessoryWatcher(allblue_accessory_watcher* watcher) noexcept : watcher_(watcher) {}
    void stop() const noexcept { allblue_classic_accessory_stop(watcher_.get()); }

    Result<std::optional<AccessoryEvent>> next_nothrow(bool wait = true) const noexcept {
        return detail::attempt([&]() -> Result<std::optional<AccessoryEvent>> {
            uint8_t attached = 0;
            allblue_device_t* raw = nullptr;
            auto status = allblue_classic_accessory_next(watcher_.get(), wait, &attached, &raw);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            if (!raw) return std::optional<AccessoryEvent>{};
            auto release = [](allblue_device_t* d) { allblue_devices_free(d, 1); };
            std::unique_ptr<allblue_device_t, decltype(release)> owned(raw, release);
            return std::optional<AccessoryEvent>{{attached != 0, detail::device_from_native(*owned)}};
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    std::optional<AccessoryEvent> next(bool wait = true) const { return next_nothrow(wait).unwrap(); }
#endif
};

inline Result<void> show_accessory_picker_nothrow(detail::Milliseconds timeout = std::chrono::seconds(60)) noexcept {
    if (!detail::valid_timeout(timeout) || !timeout.count()) return Error{Status::InvalidArg, 0, "Invalid picker timeout"};
    return detail::checked(allblue_classic_show_accessory_picker(static_cast<uint32_t>(timeout.count())));
}

inline Result<AccessoryWatcher> watch_accessories_nothrow() noexcept {
    allblue_accessory_watcher* watcher = nullptr;
    auto status = allblue_classic_watch_accessories(&watcher);
    if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
    return AccessoryWatcher(watcher);
}

#ifdef ALLBLUE_HAS_EXCEPTIONS
inline void show_accessory_picker(detail::Milliseconds timeout = std::chrono::seconds(60)) {
    show_accessory_picker_nothrow(timeout).unwrap();
}
inline AccessoryWatcher watch_accessories() { return watch_accessories_nothrow().unwrap(); }
#endif
}
