#pragma once

#include "error.hpp"

namespace allblue::hid {
class HidDiscoveryStateWatcher {
    struct Free {
        void operator()(allblue_hid_discovery_state_watcher_t* watch) const noexcept {
            allblue_hid_discovery_state_free(watch);
        }
    };
    std::unique_ptr<allblue_hid_discovery_state_watcher_t, Free> watch_;
public:
    explicit HidDiscoveryStateWatcher(allblue_hid_discovery_state_watcher_t* watch) noexcept : watch_(watch) {}
    void stop() const noexcept { allblue_hid_discovery_state_stop(watch_.get()); }

    Result<std::optional<bool>> next_nothrow(bool wait = true) const noexcept {
        return detail::attempt([&]() -> Result<std::optional<bool>> {
            int32_t state = -1;
            auto status = allblue_hid_discovery_state_next(watch_.get(), wait, &state);
            if (status != ALLBLUE_HID_OK) return detail::failure(status, allblue_hid_last_error_message());
            if (state < 0) return std::optional<bool>();
            return std::optional<bool>(state != 0);
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    std::optional<bool> next(bool wait = true) const { return next_nothrow(wait).unwrap(); }
#endif
};
}
