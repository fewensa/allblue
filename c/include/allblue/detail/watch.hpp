#pragma once

#include "flow.hpp"
#include <atomic>

namespace allblue {
enum class ConnectionState { Connecting, Connected, Disconnecting, Disconnected };
using WatchSubscription = detail::Subscription<struct ChannelWatchTag>;
using DataCallback = std::function<void(const uint8_t*, size_t)>;
using PacketDetailCallback = std::function<void(const allblue_packet_detail_t&)>;
using PacketCallback = std::function<void(const uint8_t*, size_t, const char*, const char*)>;
using StateCallback = std::function<void(ConnectionState)>;

namespace detail {
struct ChannelHandle {
    allblue_channel_t* raw = nullptr;
    std::atomic_flag updating = ATOMIC_FLAG_INIT;
    std::unique_ptr<FlowBox> flow;
    ~ChannelHandle() { allblue_channel_free(raw); }
};

template<class Callback, class Register>
Result<WatchSubscription> watch_channel(std::shared_ptr<ChannelHandle> handle,
                                        Callback cb, Register subscribe) noexcept {
    if (!cb || !handle) return failure(ALLBLUE_ERR_INVALID_ARG, "Missing channel or callback");
    return attempt([&]() -> Result<WatchSubscription> {
        auto pin = std::make_shared<CallbackPin<Callback>>(std::move(cb));
        auto id = std::make_shared<uint64_t>(0);
        WatchSubscription sub([=] {
            if (*id) allblue_channel_unwatch(handle->raw, *id);
            (void)pin;
        });
        auto status = subscribe(handle->raw, pin->context(), id.get());
        if (status != ALLBLUE_OK) return failure(status, allblue_last_error_message());
        return sub;
    });
}
}
}
