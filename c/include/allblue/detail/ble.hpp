#pragma once

#include "watch.hpp"

namespace allblue {
enum class BleAdapterState { Unknown, On, Off, Unauthorized, Unsupported };
struct BleMtu {
    std::optional<uint32_t> att_mtu, max_write_payload, peer_limit;
    uint32_t effective_payload;
};
struct BleProfileInfo {
    std::string service_uuid, write_uuid;
    std::optional<std::string> notify_uuid, flow_uuid;
    bool write_with_response;
    WriteMode write_mode;
};

template<class T>
class BleObserver {
    using Next = Result<T>(*)(const allblue_ble_observer_t*, uint32_t);
    struct Free {
        void operator()(allblue_ble_observer_t* p) const noexcept { allblue_ble_observer_free(p); }
    };
    std::unique_ptr<allblue_ble_observer_t, Free> handle_;
    Next next_;
public:
    BleObserver(allblue_ble_observer_t* handle, Next next) noexcept : handle_(handle), next_(next) {}
    void cancel() const noexcept { if (handle_) allblue_ble_observer_cancel(handle_.get()); }

    Result<T> next_nothrow(detail::Milliseconds timeout = detail::Milliseconds{UINT32_MAX}) const noexcept {
        if (!handle_ || !detail::valid_timeout(timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid BLE observer or timeout");
        return next_(handle_.get(), static_cast<uint32_t>(timeout.count()));
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    T next(detail::Milliseconds timeout = detail::Milliseconds{UINT32_MAX}) const { return next_nothrow(timeout).unwrap(); }
#endif
};

namespace detail {
inline BleMtu ble_mtu(const allblue_ble_mtu_t& m) {
    auto limit = [](uint32_t n) -> std::optional<uint32_t> { return n ? std::optional<uint32_t>(n) : std::nullopt; };
    return {limit(m.att_mtu), limit(m.max_write_payload), limit(m.peer_limit), m.effective_payload};
}
}

namespace ble {
inline Result<BleAdapterState> adapter_state_nothrow() noexcept {
    int32_t state{};
    auto status = allblue_ble_adapter_state(&state);
    if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
    return static_cast<BleAdapterState>(state);
}
inline Result<BleObserver<BleAdapterState>> watch_adapter_state_nothrow() noexcept {
    allblue_ble_observer_t* watch{};
    auto status = allblue_ble_watch_adapter_state(&watch);
    if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
    return BleObserver<BleAdapterState>(watch, [](const auto* p, uint32_t ms) -> Result<BleAdapterState> {
        int32_t state{};
        auto code = allblue_ble_adapter_state_next(p, ms, &state);
        if (code != ALLBLUE_OK) return detail::failure(code, allblue_last_error_message());
        return static_cast<BleAdapterState>(state);
    });
}
#ifdef ALLBLUE_HAS_EXCEPTIONS
inline BleAdapterState adapter_state() { return adapter_state_nothrow().unwrap(); }
inline BleObserver<BleAdapterState> watch_adapter_state() { return watch_adapter_state_nothrow().unwrap(); }
#endif
}

class BleChannel {
    friend class Channel;
    std::shared_ptr<detail::ChannelHandle> handle_;
    explicit BleChannel(std::shared_ptr<detail::ChannelHandle> h) : handle_(std::move(h)) {}
public:
    Result<std::vector<uint8_t>> read_characteristic_nothrow(const std::string& characteristic,
            const std::optional<std::string>& service = {}, detail::Milliseconds timeout = detail::Milliseconds{2000}) const noexcept {
        if (!detail::valid_timeout(timeout) || characteristic.find('\0') != std::string::npos ||
            (service && service->find('\0') != std::string::npos)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid GATT read");
        return detail::read_bytes(512, [&](auto buf, auto cap) -> Result<size_t> {
            size_t n{};
            auto status = allblue_ble_read_characteristic(handle_->raw, service ? service->c_str() : nullptr,
                characteristic.c_str(), buf, cap, static_cast<uint32_t>(timeout.count()), &n);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return n;
        });
    }
    Result<BleMtu> mtu_nothrow() const noexcept {
        allblue_ble_mtu_t value{};
        auto status = allblue_ble_mtu(handle_->raw, &value);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return detail::ble_mtu(value);
    }
    Result<BleProfileInfo> profile_info_nothrow() const noexcept {
        return detail::attempt([&]() -> Result<BleProfileInfo> {
            allblue_ble_profile_info_t p{};
            auto status = allblue_ble_profile_info(handle_->raw, &p);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return BleProfileInfo{p.service_uuid, p.write_uuid, detail::optional_string(*p.notify_uuid ? p.notify_uuid : nullptr),
                detail::optional_string(*p.flow_uuid ? p.flow_uuid : nullptr), p.write_with_response != 0, static_cast<WriteMode>(p.write_mode)};
        });
    }
    Result<BleObserver<BleMtu>> watch_mtu_nothrow() const noexcept {
        allblue_ble_observer_t* watch{};
        auto status = allblue_ble_watch_mtu(handle_->raw, &watch);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return BleObserver<BleMtu>(watch, [](const auto* p, uint32_t ms) -> Result<BleMtu> {
            allblue_ble_mtu_t value{};
            auto code = allblue_ble_mtu_next(p, ms, &value);
            if (code != ALLBLUE_OK) return detail::failure(code, allblue_last_error_message());
            return detail::ble_mtu(value);
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    std::vector<uint8_t> read_characteristic(const std::string& uuid, const std::optional<std::string>& service = {},
            detail::Milliseconds timeout = detail::Milliseconds{2000}) const { return read_characteristic_nothrow(uuid, service, timeout).unwrap(); }
    BleMtu mtu() const { return mtu_nothrow().unwrap(); }
    BleProfileInfo profile_info() const { return profile_info_nothrow().unwrap(); }
    BleObserver<BleMtu> watch_mtu() const { return watch_mtu_nothrow().unwrap(); }
#endif
};
}
