#pragma once

#include "error.hpp"

namespace allblue {
struct OpenRetry {
    uint32_t max_attempts;
    std::chrono::milliseconds delay;
    std::chrono::milliseconds timeout;
};

class OpenControl {
    struct Free {
        void operator()(allblue_open_control_t* value) const noexcept { allblue_open_control_free(value); }
    };
    std::unique_ptr<allblue_open_control_t, Free> value_;
    explicit OpenControl(allblue_open_control_t* value) noexcept : value_(value) {}
public:
    static Result<OpenControl> create_nothrow(std::optional<OpenRetry> retry = {}) noexcept {
        return detail::attempt([&]() -> Result<OpenControl> {
            allblue_open_retry_t opts{};
            if (retry) {
                if (!detail::valid_timeout(retry->delay) || !detail::valid_timeout(retry->timeout)) {
                    return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Open retry duration out of range");
                }
                opts = {sizeof(opts), retry->max_attempts, static_cast<uint32_t>(retry->delay.count()),
                        static_cast<uint32_t>(retry->timeout.count())};
            }
            allblue_open_control_t* raw = nullptr;
            auto status = allblue_open_control_new(retry ? &opts : nullptr, &raw);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return OpenControl(raw);
        });
    }
    const allblue_open_control_t* native() const noexcept { return value_.get(); }
    void cancel() const noexcept { allblue_open_control_cancel(native()); }
    Result<uint32_t> remaining_ms_nothrow() const noexcept {
        return detail::attempt([&]() -> Result<uint32_t> {
            uint32_t remaining;
            auto status = allblue_open_control_remaining(native(), &remaining);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return remaining;
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    static OpenControl create(std::optional<OpenRetry> retry = {}) { return create_nothrow(retry).unwrap(); }
    uint32_t remaining_ms() const { return remaining_ms_nothrow().unwrap(); }
#endif
};
}
