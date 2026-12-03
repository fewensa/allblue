#include "sdk.h"
#include <allblue/allblue.hpp>
#include <allblue/allblue_hid.hpp>

using namespace allblue;
using namespace std::chrono;
int sdk_net_transport(void) { return static_cast<int>(Transport::Net); }
struct Sdk {
    DiscoverSubscription scan;
    Channel ch;
    hid::ALLBlueHidDevice hid;
    WatchSubscription watch[8], state;
    hid::HidReportSubscription reports;
};
static thread_local std::string diagnostic;
static int failed(const Error &e) {
    diagnostic = e.message;
    return static_cast<int>(e.status);
}
// Both paths use the public wrapper. Copy the error while its owner is alive.
#ifdef ALLBLUE_HAS_EXCEPTIONS
#define TAKE(dest, method, ...)                                                                              \
    try {                                                                                                    \
        dest method(__VA_ARGS__);                                                                            \
        return 0;                                                                                            \
    } catch (const Exception &e) {                                                                           \
        return failed(e.error());                                                                            \
    }
#define CALL(method, ...) TAKE(, method, __VA_ARGS__)
#else
#define TAKE(dest, method, ...)                                                                              \
    {                                                                                                        \
        auto result = method##_nothrow(__VA_ARGS__);                                                         \
        if (!result.ok()) {                                                                                  \
            return failed(result.error());                                                                   \
        }                                                                                                    \
        dest std::move(result).value();                                                                      \
        return 0;                                                                                            \
    }
#define CALL(method, ...)                                                                                    \
    {                                                                                                        \
        auto result = method##_nothrow(__VA_ARGS__);                                                         \
        return result.ok() ? 0 : failed(result.error());                                                     \
    }
#endif

Sdk *sdk_new() { return new Sdk; }
void sdk_free(Sdk *s) { delete s; }
int sdk_open_udp(Sdk *s, uint16_t port, allblue_packet_detail_fn callback, void *ctx) {
    UdpEndpoint ep("127.0.0.1", port);
    auto open = [&]() -> int { TAKE(s->ch =, ALLBlue::open, ep) };
    if (int status = open()) return status;
    TAKE(s->watch[0] =, s->ch.watch_packet_details, [=](const auto &p) { callback(&p, ctx); })
}
int sdk_discover(Sdk *s, uint16_t port, uint16_t local, void *ctx) {
    NetDiscoveryConfig cfg;
    NetworkBinding bind;
    bind.local_ip = "127.0.0.1";
    cfg.bind = bind;
    if (local) {
        for (uint8_t q : {7, 8})
            cfg.udp_probes.push_back({UdpProbeTarget::Unicast, bind.local_ip, port, {q}, seconds(5), local});
    } else {
        cfg.mdns_destination = bind.local_ip + ":" + std::to_string(port);
        cfg.mdns_service_types.push_back("_pdl-datastream._tcp");
    }
    auto found = [ctx](const NetDetail &d) {
        if (!d.service_type) {
            net_payload(ctx, d.host.c_str(), d.port, d.raw_probe_response.data(), d.raw_probe_response.size());
            return;
        }
        bool id = false, mode = false;
        for (const auto &r : d.txt_records) {
            const std::string value(r.second.begin(), r.second.end());
            id |= r.first == "id" && value == "176";
            mode |= r.first == "mode" && value == "raw";
        }
        net_service(ctx, d.host.c_str(), d.port, d.service_instance_name.value_or("").c_str(),
                    d.hostname.value_or("").c_str(), d.service_type->c_str(), id && mode);
    };
    TAKE(s->scan =, ALLBlue::discover_net, cfg, found)
}
static bool radio_matches(const WifiRadioInfo &r, const std::string &bssid, unsigned mhz, int band, bool has_signal = false) {
    return r.bssid == bssid && r.frequency_mhz == mhz && static_cast<int>(r.band) == band &&
           (has_signal ? r.rssi_dbm == -60 : !r.rssi_dbm) && !r.seen_timestamp_ms;
}
int sdk_wifi_ap(int index, int mhz, int security) {
    auto result = WifiHotspot::scan_access_points_nothrow(seconds(3));
    if (!result.ok()) return false;
    const auto &ap = result.value().at(static_cast<size_t>(index));
    const int bands[] = {1, 2, 3, 2};
    return ap.ssid == "Office-" + std::to_string(index) && static_cast<int>(ap.security) == security &&
           radio_matches(ap.radio, "02:00:00:00:00:0" + std::to_string(index), mhz, bands[index], security == 3);
}
int sdk_wifi_current(void) {
    auto result = WifiHotspot::current_network_nothrow();
    if (!result.ok() || !result.value()) return false;
    const auto &info = *result.value();
    return info.ssid == "Office-2" && radio_matches(info.radio, "02:00:00:00:00:02", 5955, 3);
}
int sdk_wifi_connect(allblue_wifi_cancellation_t *token) {
    WifiHotspotConfig config;
    config.ssid = "Office-0";
    config.cancellation = token;
    config.timeout = seconds(5);
    auto result = WifiHotspot::connect_nothrow(config);
    return result.ok() ? 0 : failed(result.error());
}
int sdk_open_tcp(Sdk *s, uint16_t port) {
    TcpEndpoint ep("127.0.0.1", port);
    ep.bind.local_ip = ep.host;
    TAKE(s->ch =, ALLBlue::open, ep)
}
int sdk_open(Sdk *s, Peer *p, int cap, int mode) {
    CustomEndpoint ep(contract_table(p), cap, static_cast<WriteMode>(mode));
    TAKE(s->ch =, ALLBlue::open, ep)
}
int sdk_hid_open(Sdk *s, Peer *p, int features) {
    TAKE(s->hid =, hid::ALLBlueHidDevice::open_custom, contract_hid_table(p, features))
}
int sdk_read(Sdk *s, uint8_t *b, size_t n, int ms, size_t *len) {
    TAKE(*len =, s->ch.read, b, n, milliseconds(ms))
}
int sdk_exact(Sdk *s, uint8_t *b, size_t n, int ms) { CALL(s->ch.read_exact, b, n, milliseconds(ms)) }
int sdk_poll(Sdk *s, uint8_t *b, size_t n, size_t *len) { TAKE(*len =, s->ch.try_read, b, n) }
int sdk_write(Sdk *s, const uint8_t *b, size_t n) { CALL(s->ch.write, b, n) }
const char *sdk_message(Sdk *) { return diagnostic.c_str(); }
int sdk_clear(Sdk *s) { CALL(s->ch.clear_read_buffer) }
int sdk_close(Sdk *s) { CALL(s->ch.close) }
int sdk_flow(Sdk *s, int credits, int mtu) {
    if (credits < 0) {
        CALL(s->ch.set_custom_flow, nullptr)
    }
    CustomFlowConfig config(credits, mtu, [](auto b, size_t n) {
        return FlowDecision{n ? b[0] : 0, n >= 3 ? std::optional<uint32_t>(b[1] | b[2] << 8) : std::nullopt};
    });
    CALL(s->ch.set_custom_flow, std::move(config))
}
int sdk_watch(Sdk *s, int slot, Receive cb, void *ctx) {
    TAKE(s->watch[slot] =, s->ch.watch, [=](auto b, size_t n) { cb(b, n, ctx); })
}
int sdk_unwatch(Sdk *s, int slot) {
    s->watch[slot].cancel();
    return 0;
}
int sdk_state_watch(Sdk *s, allblue_watch_state_fn cb, void *ctx) {
    TAKE(s->state =, s->ch.watch_state, [=](auto state) { cb(static_cast<int>(state), ctx); })
}
int sdk_output(Sdk *s, uint8_t id, const uint8_t *b, size_t n, size_t *len) {
    TAKE(*len =, s->hid.write_output_report, id, b, n)
}
int sdk_send(Sdk *s, uint8_t id, const uint8_t *b, size_t n) { CALL(s->hid.send_feature_report, id, b, n) }
int sdk_feature(Sdk *s, uint8_t id, uint8_t *b, size_t n, size_t *len) {
    TAKE(*len =, s->hid.get_feature_report, id, b, n)
}
int sdk_input(Sdk *s, uint8_t *id, uint8_t *b, size_t n, int ms, size_t *len) {
    auto receive = [&](hid::ReportSize report) {
        *id = report.first;
        *len = report.second;
    };
#ifdef ALLBLUE_HAS_EXCEPTIONS
    try {
        receive(s->hid.read_input_report(b, n, milliseconds(ms)));
        return 0;
    } catch (const Exception &e) {
        return failed(e.error());
    }
#else
    auto result = s->hid.read_input_report_nothrow(b, n, milliseconds(ms));
    if (!result.ok())
        return failed(result.error());
    receive(result.value());
    return 0;
#endif
}
int sdk_hid_watch(Sdk *s, allblue_hid_watch_report_fn cb, void *ctx) {
    TAKE(s->reports =, s->hid.watch_input_reports, [=](auto id, auto b, size_t n) { cb(id, b, n, ctx); })
}
int sdk_hid_clear(Sdk *s) { CALL(s->hid.clear_read_buffer) }
int sdk_hid_close(Sdk *s) { CALL(s->hid.close) }
