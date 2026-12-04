#pragma once

#include "flow.hpp"
#include <atomic>

namespace allblue {
enum class ConnectionState { Connecting, Connected, Disconnecting, Disconnected };
enum class DisconnectKind {
    LocalClose = ALLBLUE_DISCONNECT_LOCAL_CLOSE,
    DeviceRemoved = ALLBLUE_DISCONNECT_DEVICE_REMOVED,
    BluetoothLinkLost = ALLBLUE_DISCONNECT_BLUETOOTH_LINK_LOST,
    NetworkLost = ALLBLUE_DISCONNECT_NETWORK_LOST,
    PeerClosed = ALLBLUE_DISCONNECT_PEER_CLOSED,
    TransportError = ALLBLUE_DISCONNECT_TRANSPORT_ERROR,
    Unknown = ALLBLUE_DISCONNECT_UNKNOWN,
};
struct DisconnectReason {
    DisconnectKind kind;
    std::optional<Error> diagnostic;
};
using WatchSubscription = detail::Subscription<struct ChannelWatchTag>;
using DataCallback = std::function<void(const uint8_t*, size_t)>;
using PacketDetailCallback = std::function<void(const allblue_packet_detail_t&)>;
using PacketCallback = std::function<void(const uint8_t*, size_t, const char*, const char*)>;
using StateCallback = std::function<void(ConnectionState)>;

namespace detail {
struct ChannelHandle {
    bool is_ble = false;
    allblue_channel_t* raw = nullptr;
    std::atomic_flag updating = ATOMIC_FLAG_INIT;
    std::unique_ptr<FlowBox> flow;
    std::shared_ptr<FlowBox> prepared_flow;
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
