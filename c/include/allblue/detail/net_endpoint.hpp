#pragma once

#include "flow.hpp"

namespace allblue {
namespace detail {
using EndpointOperation = std::function<Result<void>(const allblue_endpoint_t&)>;
}
struct NetworkBinding {
    std::string interface_name, local_ip;
    uint32_t interface_index = 0;
    uint64_t network_handle = 0;

    allblue_network_binding_t native() const noexcept {
        return {interface_name.empty() ? nullptr : interface_name.c_str(), interface_index,
                local_ip.empty() ? nullptr : local_ip.c_str(), network_handle};
    }
    static NetworkBinding copy(const allblue_network_binding_t& b) {
        return {b.interface_name ? b.interface_name : "", b.local_ip ? b.local_ip : "",
                b.interface_index, b.network_handle};
    }
};

enum class WifiSecurity { Open, Wpa2Personal, Wpa3Personal, Unsupported = ALLBLUE_WIFI_SECURITY_UNSUPPORTED };
struct WifiHotspotConfig {
    std::string ssid;
    bool match_prefix = false, join_once = true;
    WifiSecurity security = WifiSecurity::Open;
    std::optional<std::string> passphrase;
    const allblue_wifi_cancellation_t* cancellation = nullptr;
    detail::Milliseconds timeout{30000};
    allblue_wifi_config_t native() const noexcept {
        return {sizeof(allblue_wifi_config_t), ssid.c_str(), match_prefix, static_cast<uint8_t>(!join_once),
                static_cast<int32_t>(security), passphrase ? passphrase->c_str() : nullptr,
                static_cast<uint32_t>(timeout.count()), cancellation};
    }
};

struct TcpKeepalive {
    uint32_t idle_seconds = 10, interval_seconds = 3, retries = 3;
};

enum class OverflowPolicy { Default, Block, DropOldest, DropNewest };
class TcpEndpoint {
    friend class ALLBlue;
    Result<void> with_options(std::unique_ptr<detail::FlowBox>&, const detail::EndpointOperation& operation) const {
        if (!detail::valid_timeout(connect_timeout))
            return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid TCP connect timeout");
        allblue_tcp_endpoint_t opts{};
        opts.struct_size = sizeof(opts);
        opts.host = host.c_str();
        opts.port = port;
        opts.connect_timeout_ms = static_cast<uint32_t>(connect_timeout.count());
        opts.enable_nagle = !nodelay;
        opts.disable_keepalive = !keepalive;
        if (keepalive) {
            opts.keepalive_idle_secs = keepalive->idle_seconds;
            opts.keepalive_interval_secs = keepalive->interval_seconds;
            opts.keepalive_retries = keepalive->retries;
        }
        opts.read_buffer_capacity = read_buffer_capacity;
        opts.overflow_policy = static_cast<size_t>(overflow_policy);
        opts.recv_buffer_size = recv_buffer_size;
        opts.send_buffer_size = send_buffer_size;
        auto binding = bind.native();
        opts.bind = (binding.interface_name || binding.interface_index || binding.local_ip || binding.network_handle) ? &binding : nullptr;
        allblue_wifi_config_t hotspot{};
        if (wifi) {
            if (!detail::valid_timeout(wifi->timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid hotspot timeout");
            hotspot = wifi->native();
            opts.wifi = &hotspot;
        }
        return operation({sizeof(allblue_endpoint_t), 5, &opts});
    }
public:
    TcpEndpoint(std::string host, uint16_t port) : host(std::move(host)), port(port) {}
    std::string host;
    uint16_t port;
    NetworkBinding bind;
    std::optional<WifiHotspotConfig> wifi;
    detail::Milliseconds connect_timeout{5000};
    bool nodelay = true;
    std::optional<TcpKeepalive> keepalive{TcpKeepalive{}};
    OverflowPolicy overflow_policy = OverflowPolicy::Default;
    size_t read_buffer_capacity = 0;
    size_t recv_buffer_size = 0, send_buffer_size = 0;
};

class UdpEndpoint {
    friend class ALLBlue;
    Result<void> with_options(std::unique_ptr<detail::FlowBox>&, const detail::EndpointOperation& operation) const {
        allblue_udp_endpoint_t opts{};
        opts.struct_size = sizeof(opts);
        opts.remote_host = remote_host.c_str();
        opts.remote_port = remote_port;
        opts.local_port = local_port;
        opts.broadcast = broadcast;
        opts.max_datagram_size = max_datagram_size;
        opts.multicast_group = multicast_group.empty() ? nullptr : multicast_group.c_str();
        auto binding = bind.native();
        opts.bind = (binding.interface_name || binding.interface_index || binding.local_ip || binding.network_handle) ? &binding : nullptr;
        allblue_wifi_config_t hotspot{};
        if (wifi) {
            if (!detail::valid_timeout(wifi->timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid hotspot timeout");
            hotspot = wifi->native();
            opts.wifi = &hotspot;
        }
        return operation({sizeof(allblue_endpoint_t), 6, &opts});
    }
public:
    UdpEndpoint(std::string host, uint16_t port) : remote_host(std::move(host)), remote_port(port) {}
    std::string remote_host, multicast_group;
    uint16_t remote_port, local_port = 0, max_datagram_size = 1472;
    bool broadcast = false;
    NetworkBinding bind;
    std::optional<WifiHotspotConfig> wifi;
};

enum class NetProtocol { Tcp, Udp };
struct NetDetail {
    std::string host;
    uint16_t port;
    NetProtocol protocol;
    NetworkBinding bind;
    std::optional<std::string> hostname, service_type;
    std::vector<std::pair<std::string, std::vector<uint8_t>>> txt_records;
    std::vector<uint8_t> raw_probe_response;
    std::optional<std::string> service_instance_name;

    static NetDetail copy(const allblue_net_detail_t& n) {
        NetDetail result{n.host, n.port, static_cast<NetProtocol>(n.protocol), NetworkBinding::copy(n.bind),
                         detail::optional_string(n.hostname), detail::optional_string(n.service_type), {}, {}, {}};
        for (size_t i = 0; i < n.txt_count; ++i) {
            const auto& t = n.txt_records[i];
            auto& record = result.txt_records.emplace_back(t.key, std::vector<uint8_t>{});
            if (t.length) record.second.assign(t.value, t.value + t.length);
        }
        if (n.raw_probe_length)
            result.raw_probe_response.assign(n.raw_probe_response, n.raw_probe_response + n.raw_probe_length);
        return result;
    }
};
}
