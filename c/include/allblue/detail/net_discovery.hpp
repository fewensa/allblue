#pragma once

#include "net_endpoint.hpp"

namespace allblue {
enum class UdpProbeTarget { SubnetBroadcast, GlobalBroadcast, Multicast, Unicast, DirectedBroadcast, HostSweep };

struct UdpProbeSpec {
    UdpProbeTarget target;
    std::string host;
    uint16_t port;
    std::vector<uint8_t> payload;
    detail::Milliseconds interval{1000};
    uint16_t response_port = 0;
    detail::Milliseconds start_after{0};
    uint16_t max_hosts = 0;
};

struct NetDiscoveryConfig {
    std::optional<NetworkBinding> bind;
    std::vector<UdpProbeSpec> udp_probes;
    std::vector<std::string> mdns_service_types;
    std::vector<std::pair<std::string, uint16_t>> tcp_candidates;
    std::string mdns_destination;
    bool deduplicate_responses = true;
    bool stop_udp_on_first_match = false;
    bool interactive = false;
};

enum class InterfaceKind { Unknown, Wifi, Ethernet, Cellular, Loopback, Tunnel };
struct NetInterface {
    NetworkBinding bind;
    uint8_t prefix_len;
    InterfaceKind kind;
};
class ALLBlueNet {
public:
    static Result<std::vector<NetInterface>> interfaces_nothrow() noexcept {
        return detail::attempt([]() -> Result<std::vector<NetInterface>> {
            struct Rows { std::vector<NetInterface> values; bool failed = false; } rows;
            auto status = allblue_net_interfaces([](const allblue_net_interface_t* item, void* context) noexcept {
                auto& out = *static_cast<Rows*>(context);
#ifdef ALLBLUE_HAS_EXCEPTIONS
                try {
#endif
                    out.values.push_back({NetworkBinding::copy(item->bind), item->prefix_len, static_cast<InterfaceKind>(item->kind)});
#ifdef ALLBLUE_HAS_EXCEPTIONS
                } catch (...) { out.failed = true; }
#endif
            }, &rows);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            if (rows.failed) return detail::failure(ALLBLUE_ERR_INTERNAL, "Cannot copy interface snapshot");
            return std::move(rows.values);
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    static std::vector<NetInterface> interfaces() { return interfaces_nothrow().unwrap(); }
#endif
};
using NetDiscoveryFinished = std::function<void(Result<void>)>;

namespace detail {
inline NetDetail copy_resolved_detail(const allblue_net_detail_t& n) {
    auto result = NetDetail::copy(n);
    result.service_instance_name = optional_string(allblue_net_service_instance_name(&n));
    return result;
}
struct NetDiscoveryCallbacks {
    std::function<bool(const NetDetail&)> filter;
    std::function<void(const NetDetail&)> notify;
    NetDiscoveryFinished finished;

    static uint8_t accept(const allblue_net_detail_t* raw, void* ctx) noexcept {
        uint8_t accepted = 0;
        callback<NetDiscoveryCallbacks>(ctx, [&](auto& f) { accepted = f.filter(copy_resolved_detail(*raw)); });
        return accepted;
    }
    static void arrived(const allblue_net_detail_t* raw, void* ctx) noexcept {
        callback<NetDiscoveryCallbacks>(ctx, [&](auto& f) { f.notify(copy_resolved_detail(*raw)); });
    }
    static void finish(int32_t status, const char* message, void* ctx) noexcept {
        callback<NetDiscoveryCallbacks>(ctx, [&](auto& f) {
            if (status == ALLBLUE_OK) f.finished(Result<void>::success());
            else f.finished(failure(status, message));
        });
    }
};
template<class Subscription>
Result<Subscription> discover_net(const NetDiscoveryConfig& config,
                                  std::function<void(const NetDetail&)> callback,
                                  std::function<bool(const NetDetail&)> filter, NetDiscoveryFinished finished) noexcept {
    return attempt([&]() -> Result<Subscription> {
        std::vector<allblue_udp_probe_t> probes;
        std::vector<allblue_udp_schedule_t> schedules;
        std::vector<allblue_net_candidate_t> candidates;
        std::vector<const char*> services;
        for (const auto& p : config.udp_probes) {
            if (!valid_timeout(p.start_after)) return failure(ALLBLUE_ERR_INVALID_ARG, "Invalid probe delay");
            schedules.push_back({static_cast<uint32_t>(p.start_after.count()), p.max_hosts});
            if (!valid_timeout(p.interval)) return failure(ALLBLUE_ERR_INVALID_ARG, "Invalid probe interval");
            probes.push_back({static_cast<int32_t>(p.target), p.host.c_str(), p.port, p.response_port,
                              static_cast<uint32_t>(p.interval.count()), p.payload.data(), p.payload.size()});
        }
        for (const auto& c : config.tcp_candidates) candidates.push_back({c.first.c_str(), c.second});
        for (const auto& s : config.mdns_service_types) services.push_back(s.c_str());
        allblue_network_binding_t binding{};
        if (config.bind) binding = config.bind->native();
        allblue_net_discovery_options_t options{
            sizeof(options), config.bind ? &binding : nullptr, probes.data(), probes.size(),
            services.data(), services.size(), candidates.data(), candidates.size(),
            config.mdns_destination.empty() ? nullptr : config.mdns_destination.c_str(),
            static_cast<uint8_t>(!config.deduplicate_responses), schedules.data(), nullptr,
            finished ? NetDiscoveryCallbacks::finish : nullptr,
            static_cast<uint8_t>(config.stop_udp_on_first_match), 0
        };
        return discover<Subscription, allblue_discoverer_t>(
            NetDiscoveryCallbacks{std::move(filter), std::move(callback), std::move(finished)}, [&](auto predicate, auto notify, void* ctx, auto out) {
                options.filter = predicate;
                return allblue_discover_net_with_access(&options, static_cast<uint8_t>(config.interactive), nullptr,
                                                        notify, ctx, out);
            }, allblue_discover_stop, allblue_last_error_message);
    });
}
}
}
