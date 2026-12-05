#pragma once

#include "net_endpoint.hpp"

namespace allblue {
enum class WifiBand { Unknown, Band2Ghz, Band5Ghz, Band6Ghz };
struct WifiRadioInfo {
    std::optional<std::string> bssid;
    std::optional<int16_t> rssi_dbm;
    std::optional<uint32_t> frequency_mhz;
    std::optional<uint64_t> seen_timestamp_ms;
    WifiBand band;
    static WifiRadioInfo copy(const allblue_wifi_radio_t& r) {
        return {detail::optional_string(r.bssid), r.has_rssi ? std::optional<int16_t>(r.rssi_dbm) : std::nullopt,
                r.frequency_mhz ? std::optional<uint32_t>(r.frequency_mhz) : std::nullopt,
                r.has_timestamp ? std::optional<uint64_t>(r.seen_timestamp_ms) : std::nullopt, static_cast<WifiBand>(r.band)};
    }
};
struct WifiAccessPoint { std::string ssid; WifiSecurity security; WifiRadioInfo radio; };
struct WifiHotspotInfo {
    std::string ssid;
    uint8_t prefix_len;
    std::optional<std::string> gateway_ip;
    NetworkBinding bind;
    WifiRadioInfo radio;
};


enum class WifiHotspotState {
    Connected = ALLBLUE_WIFI_HOTSPOT_CONNECTED,
    Unknown = ALLBLUE_WIFI_HOTSPOT_UNKNOWN,
    Lost = ALLBLUE_WIFI_HOTSPOT_LOST,
};

class WifiHotspotStateWatch {
    struct Free {
        void operator()(allblue_wifi_state_watch_t* p) const noexcept { allblue_wifi_state_free(p); }
    };
    std::unique_ptr<allblue_wifi_state_watch_t, Free> watch_;

public:
    explicit WifiHotspotStateWatch(allblue_wifi_state_watch_t* watch) noexcept : watch_(watch) {}
    void cancel() const noexcept { allblue_wifi_state_cancel(watch_.get()); }

    Result<std::optional<WifiHotspotState>> next_nothrow(uint32_t timeout_ms = UINT32_MAX) const noexcept {
        return detail::attempt([&]() -> Result<std::optional<WifiHotspotState>> {
            int32_t state = -1;
            auto status = allblue_wifi_state_next(watch_.get(), timeout_ms, &state);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            if (state < 0) return std::optional<WifiHotspotState>();
            return std::optional<WifiHotspotState>(static_cast<WifiHotspotState>(state));
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    std::optional<WifiHotspotState> next(uint32_t timeout_ms = UINT32_MAX) const {
        return next_nothrow(timeout_ms).unwrap();
    }
#endif
};

class WifiHotspotSession {
    friend class WifiHotspot;
    struct Close {
        void operator()(allblue_wifi_session_t* p) const noexcept { allblue_wifi_session_close(p); }
    };
    std::unique_ptr<allblue_wifi_session_t, Close> handle_;
    WifiHotspotInfo info_;
    WifiHotspotSession(allblue_wifi_session_t* p, WifiHotspotInfo info)
        : handle_(p), info_(std::move(info)) {}
public:
    const WifiHotspotInfo& info() const noexcept { return info_; }
    Result<WifiHotspotStateWatch> watch_state_nothrow() const noexcept {
        return detail::attempt([&]() -> Result<WifiHotspotStateWatch> {
            allblue_wifi_state_watch_t* watch = nullptr;
            auto status = allblue_wifi_session_watch_state(handle_.get(), &watch);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return WifiHotspotStateWatch(watch);
        });
    }
    Result<void> close_nothrow() noexcept {
        return detail::checked(allblue_wifi_session_close(handle_.release()));
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    void close() { close_nothrow().unwrap(); }
    WifiHotspotStateWatch watch_state() const { return watch_state_nothrow().unwrap(); }
#endif
};

class WifiHotspot {
    struct Info {
        std::optional<WifiHotspotInfo> value;
        bool failed = false;
        static void receive(const allblue_wifi_info_t* info, void* context) noexcept {
            auto& out = *static_cast<Info*>(context);
            out.failed = !detail::attempt([&]() -> Result<void> {
                out.value = WifiHotspotInfo{info->ssid, info->prefix_len, detail::optional_string(info->gateway_ip),
                                            NetworkBinding::copy(info->bind), WifiRadioInfo::copy(*allblue_wifi_info_radio(info))};
                return {};
            }).ok();
        }
    };
public:
    static Result<std::vector<WifiAccessPoint>> scan_access_points_nothrow(detail::Milliseconds timeout) noexcept {
        if (!detail::valid_timeout(timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid scan timeout");
        struct Scan { std::vector<WifiAccessPoint> items; bool failed = false; } scan;
        auto receive = [](const allblue_wifi_access_point_t* ap, void* ctx) noexcept {
            auto& out = *static_cast<Scan*>(ctx);
            if (!out.failed) out.failed = !detail::attempt([&]() -> Result<void> {
                out.items.push_back({ap->ssid, static_cast<WifiSecurity>(ap->security), WifiRadioInfo::copy(*allblue_wifi_access_point_radio(ap))});
                return {};
            }).ok();
        };
        auto status = allblue_wifi_scan(static_cast<uint32_t>(timeout.count()), receive, &scan);
        if (status) return detail::failure(status, allblue_last_error_message());
        if (scan.failed) return detail::failure(ALLBLUE_ERR_INTERNAL, "Cannot copy access point");
        return std::move(scan.items);
    }
    static Result<std::optional<WifiHotspotInfo>> current_network_nothrow() noexcept {
        Info out;
        auto status = allblue_wifi_current(Info::receive, &out);
        if (status) return detail::failure(status, allblue_last_error_message());
        if (out.failed) return detail::failure(ALLBLUE_ERR_INTERNAL, "Cannot copy hotspot information");
        return std::move(out.value);
    }
    static Result<WifiHotspotSession> connect_nothrow(const WifiHotspotConfig& config) noexcept {
        if (!detail::valid_timeout(config.timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid hotspot timeout");
        auto opts = config.native();
        Info out;
        allblue_wifi_session_t* handle = nullptr;
        auto status = allblue_wifi_connect(&opts, Info::receive, &out, &handle);
        if (status) return detail::failure(status, allblue_last_error_message());
        if (!out.value || out.failed) {
            allblue_wifi_session_close(handle);
            return detail::failure(ALLBLUE_ERR_INTERNAL, "Cannot copy hotspot information");
        }
        return WifiHotspotSession(handle, std::move(*out.value));
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    static std::vector<WifiAccessPoint> scan_access_points(detail::Milliseconds timeout) {
        return scan_access_points_nothrow(timeout).unwrap();
    }
    static std::optional<WifiHotspotInfo> current_network() { return current_network_nothrow().unwrap(); }
    static WifiHotspotSession connect(const WifiHotspotConfig& config) { return connect_nothrow(config).unwrap(); }
#endif
};
}
