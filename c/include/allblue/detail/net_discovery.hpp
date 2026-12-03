#pragma once

#include "net_endpoint.hpp"

namespace allblue {
enum class UdpProbeTarget { SubnetBroadcast, GlobalBroadcast, Multicast, Unicast };

struct UdpProbeSpec {
    UdpProbeTarget target;
    std::string host;
    uint16_t port;
    std::vector<uint8_t> payload;
    detail::Milliseconds interval{1000};
    uint16_t response_port = 0;
};

struct NetDiscoveryConfig {
    std::optional<NetworkBinding> bind;
    std::vector<UdpProbeSpec> udp_probes;
    std::vector<std::string> mdns_service_types;
    std::vector<std::pair<std::string, uint16_t>> tcp_candidates;
    std::string mdns_destination;
    bool deduplicate_responses = true;
};

namespace detail {
inline NetDetail copy_resolved_detail(const allblue_net_detail_t& n) {
    auto result = NetDetail::copy(n);
    result.service_instance_name = optional_string(allblue_net_service_instance_name(&n));
    return result;
}
template<class Subscription>
Result<Subscription> discover_net(const NetDiscoveryConfig& config,
                                  std::function<void(const NetDetail&)> callback) noexcept {
    using Callbacks = DiscoveryCallbacks<NetDetail, allblue_net_detail_t, copy_resolved_detail>;
    return attempt([&]() -> Result<Subscription> {
        std::vector<allblue_udp_probe_t> probes;
        std::vector<allblue_net_candidate_t> candidates;
        std::vector<const char*> services;
        for (const auto& p : config.udp_probes) {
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
            static_cast<uint8_t>(!config.deduplicate_responses)
        };
        return discover<Subscription, allblue_discoverer_t>(
            Callbacks{{}, std::move(callback)}, [&](auto, auto notify, void* ctx, auto out) {
                return allblue_discover_net(&options, notify, ctx, out);
            }, allblue_discover_stop, allblue_last_error_message);
    });
}
}
}
