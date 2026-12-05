#pragma once

#include "access.hpp"
#include "channel.hpp"
#include "discovery_state.hpp"
#include "endpoint.hpp"
#include "net_discovery.hpp"

namespace allblue {
struct BleManufacturerRecord { uint16_t company_id; std::vector<uint8_t> data; };
struct BleDetail {
    int16_t rssi;
    bool connectable;
    uint16_t manufacturer_company_id;
    std::vector<uint8_t> manufacturer_data;
    std::vector<std::string> service_uuids;
    std::optional<std::string> local_name{}, address{};
    std::optional<int16_t> tx_power_dbm{};
    std::unordered_map<std::string, std::vector<uint8_t>> service_data{};
    std::vector<BleManufacturerRecord> manufacturer_records{};
};
struct ClassicDetail { int16_t rssi; bool paired; std::vector<std::string> service_uuids; };
using UsbInterfaceDescriptor = allblue_usb_interface_t;
struct UsbDetail {
    uint16_t vid, pid;
    int32_t interface_number;
    std::optional<std::string> serial_number;
    std::optional<std::string> device_name{};
    std::vector<UsbInterfaceDescriptor> interfaces{};
};
struct SerialDetail { std::string path; uint16_t vid, pid; std::optional<std::string> serial_number; };

struct ALLBlueDevice {
    std::string id;
    std::optional<std::string> name;
    Transport transport;
    std::variant<BleDetail, ClassicDetail, UsbDetail, SerialDetail, NetDetail> detail;

    Endpoint to_endpoint() const {
        if (auto net = std::get_if<NetDetail>(&detail)) {
            if (net->protocol == NetProtocol::Tcp) {
                TcpEndpoint ep(net->host, net->port);
                ep.bind = net->bind;
                return ep;
            }
            UdpEndpoint ep(net->host, net->port);
            ep.bind = net->bind;
            return ep;
        }
        if (auto usb = std::get_if<UsbDetail>(&detail)) {
            UsbEndpoint ep(usb->vid, usb->pid);
            ep.device_id(id).interface_number(usb->interface_number);
            if (usb->serial_number) ep.serial_number(*usb->serial_number);
            return ep;
        }
        if (auto serial = std::get_if<SerialDetail>(&detail)) return SerialEndpoint(serial->path);
        if (std::holds_alternative<ClassicDetail>(detail)) return ClassicEndpoint::spp(id);
        return BleEndpoint(id);
    }
};
using DevicePredicate = std::function<bool(const ALLBlueDevice&)>;
using DeviceCallback = std::function<void(const ALLBlueDevice&)>;
using DiscoverSubscription = detail::Subscription<struct DiscoverTag>;

namespace detail {
inline ALLBlueDevice device_from_native(const allblue_device_t& raw) {
    ALLBlueDevice d{raw.id, optional_string(raw.name), static_cast<Transport>(raw.transport), {}};
    std::vector<std::string> services;
    for (size_t i = 0; i < raw.service_uuids_len; ++i) services.emplace_back(raw.service_uuids[i]);
    switch (d.transport) {
    case Transport::Usb: {
        UsbDetail usb{raw.vid, raw.pid, raw.interface_number, optional_string(raw.serial_number)};
        usb.device_name = optional_string(raw.path);
        if (usb.device_name) {
            const allblue_usb_interface_t* items = nullptr;
            size_t count = 0;
            if (allblue_device_usb_interfaces(&raw, &items, &count) == ALLBLUE_OK && count)
                usb.interfaces.assign(items, items + count);
        }
        d.detail = std::move(usb);
        break;
    }
    case Transport::Serial:
        d.detail = SerialDetail{raw.path ? raw.path : raw.id, raw.vid, raw.pid, optional_string(raw.serial_number)};
        break;
    case Transport::Classic:
        d.detail = ClassicDetail{raw.rssi, raw.paired != 0, std::move(services)};
        break;
    default:
        BleDetail ble{raw.rssi, raw.connectable != 0, raw.manufacturer_company_id, {}, std::move(services)};
        if (raw.manufacturer_data_len)
            ble.manufacturer_data.assign(raw.manufacturer_data, raw.manufacturer_data + raw.manufacturer_data_len);
        allblue_ble_advertisement_t ad{};
        if (allblue_device_ble_advertisement(&raw, &ad) == ALLBLUE_OK) {
            ble.local_name = optional_string(ad.metadata.local_name);
            ble.address = optional_string(ad.address);
            if (ad.metadata.has_tx_power_level) ble.tx_power_dbm = ad.metadata.tx_power_level;
            for (size_t i = 0; i < ad.metadata.service_data_count; ++i) {
                allblue_ble_service_data_t entry{};
                if (allblue_device_ble_service_data(&raw, i, &entry) == ALLBLUE_OK) {
                    auto& bytes = ble.service_data[std::string(entry.uuid, entry.uuid_len)];
                    if (entry.data_len) bytes.assign(entry.data, entry.data + entry.data_len);
                }
            }
            for (size_t i = 0; i < ad.manufacturer_record_count; ++i) {
                allblue_ble_manufacturer_record_t r{};
                if (allblue_device_ble_manufacturer_record(&raw, i, &r) == ALLBLUE_OK) {
                    BleManufacturerRecord record{r.company_id, {}};
                    if (r.data_len) record.data.assign(r.data, r.data + r.data_len);
                    ble.manufacturer_records.push_back(std::move(record));
                }
            }
        }
        d.detail = std::move(ble);
    }
    return d;
}
}

/// Concrete transports compiled into the linked ALLBlue library for this OS.
inline std::vector<Transport> supported_transports() {
    const auto mask = allblue_supported_transports();
    std::vector<Transport> result;
    for (auto kind : {Transport::Ble, Transport::Classic, Transport::Usb, Transport::Serial, Transport::Net}) {
        if (mask & (1u << static_cast<int32_t>(kind))) result.push_back(kind);
    }
    return result;
}

inline bool supports_transport(Transport kind) noexcept {
    const auto mask = allblue_supported_transports();
    const auto code = static_cast<int32_t>(kind);
    if (kind == Transport::All) return mask != 0;
    return code >= ALLBLUE_TRANSPORT_BLE && code <= ALLBLUE_TRANSPORT_NET && (mask & (1u << code));
}

class ALLBlue {
    using Callbacks = detail::DiscoveryCallbacks<ALLBlueDevice, allblue_device_t, detail::device_from_native>;
    static Result<AccessResult> access(const AccessRequest&, bool, const OpenControl*) noexcept;
public:
    static std::vector<Transport> supported_transports() { return allblue::supported_transports(); }
    static bool supports_transport(Transport kind) noexcept { return allblue::supports_transport(kind); }
    static Result<AccessResult> request_access_nothrow(const AccessRequest& request, const OpenControl* control = nullptr) noexcept {
        return access(request, true, control);
    }
    static Result<AccessResult> access_status_nothrow(const AccessRequest& request, const OpenControl* control = nullptr) noexcept {
        return access(request, false, control);
    }
    static Result<Channel> open_nothrow(const Endpoint&, const OpenOptions&) noexcept;
    static Result<Channel> open_nothrow(const PreparedEndpoint&, const OpenOptions& = {}) noexcept;
    ALLBlue() = delete;
    static Result<bool> is_discovering_nothrow(Transport transport) noexcept {
        return detail::attempt([&]() -> Result<bool> {
            uint8_t active = 0;
            auto status = allblue_is_discovering(static_cast<int32_t>(transport), &active);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return active != 0;
        });
    }
    static Result<DiscoveryStateWatcher> watch_discovery_state_nothrow(Transport transport) noexcept {
        return detail::attempt([&]() -> Result<DiscoveryStateWatcher> {
            allblue_discovery_state_watcher_t* watch = nullptr;
            auto status = allblue_watch_discovery_state(static_cast<int32_t>(transport), &watch);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return DiscoveryStateWatcher(watch);
        });
    }
    static Result<Channel> open_nothrow(const Endpoint& ep) noexcept {
        return open_nothrow(ep, OpenOptions{});
    }
    static Result<Channel> open_tcp_nothrow(const TcpEndpoint& ep) noexcept {
        return detail::attempt([&] { return open_nothrow(ep); });
    }
    static Result<Channel> open_udp_nothrow(const UdpEndpoint& ep) noexcept {
        return detail::attempt([&] { return open_nothrow(ep); });
    }
    static Result<DiscoverSubscription> discover_net_nothrow(const NetDiscoveryConfig& config,
            std::function<void(const NetDetail&)> callback, std::function<bool(const NetDetail&)> filter = {},
            NetDiscoveryFinished finished = {}) noexcept {
        return detail::discover_net<DiscoverSubscription>(config, std::move(callback), std::move(filter), std::move(finished));
    }
    static Result<std::vector<ALLBlueDevice>> devices_nothrow(Transport transport = Transport::All, DevicePredicate filter = {}) noexcept {
        return detail::attempt([&]() -> Result<std::vector<ALLBlueDevice>> {
            auto accept = filter ? Callbacks::accept : nullptr;
            detail::CallbackPin<Callbacks> pin({std::move(filter), {}});
            allblue_device_t* list = nullptr;
            size_t count = 0;
            auto status = allblue_devices(static_cast<int32_t>(transport), accept, pin.context(), &list, &count);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            return detail::snapshot<ALLBlueDevice>(list, count, detail::device_from_native, allblue_devices_free);
        });
    }
    static Result<DiscoverSubscription> discover_nothrow(Transport transport, DeviceCallback on_device, DevicePredicate filter = {}) noexcept {
        return discover_nothrow(transport, std::move(on_device), std::move(filter), false);
    }
    static Result<DiscoverSubscription> discover_nothrow(Transport transport, DeviceCallback on_device, DevicePredicate filter, bool interactive) noexcept {
        return detail::discover<DiscoverSubscription, allblue_discoverer_t>(
            Callbacks{std::move(filter), std::move(on_device)},
            [transport, interactive](auto predicate, auto notify, void* ctx, auto out) {
                return allblue_discover_with_options(static_cast<int32_t>(transport), interactive, predicate, notify, ctx, out);
            }, allblue_discover_stop, allblue_last_error_message);
    }

#ifdef ALLBLUE_HAS_EXCEPTIONS
    static AccessResult request_access(const AccessRequest& request, const OpenControl* control = nullptr) {
        return request_access_nothrow(request, control).unwrap();
    }
    static AccessResult access_status(const AccessRequest& request, const OpenControl* control = nullptr) {
        return access_status_nothrow(request, control).unwrap();
    }
    static Channel open(const Endpoint& endpoint, const OpenOptions& options) {
        return open_nothrow(endpoint, options).unwrap();
    }
    static Channel open(const PreparedEndpoint& endpoint, const OpenOptions& options = {}) {
        return open_nothrow(endpoint, options).unwrap();
    }
    static bool is_discovering(Transport transport) { return is_discovering_nothrow(transport).unwrap(); }
    static DiscoveryStateWatcher watch_discovery_state(Transport transport) {
        return watch_discovery_state_nothrow(transport).unwrap();
    }
    static Channel open_tcp(const TcpEndpoint& ep) { return open_tcp_nothrow(ep).unwrap(); }
    static Channel open_udp(const UdpEndpoint& ep) { return open_udp_nothrow(ep).unwrap(); }
    static DiscoverSubscription discover_net(const NetDiscoveryConfig& config,
            std::function<void(const NetDetail&)> callback, std::function<bool(const NetDetail&)> filter = {},
            NetDiscoveryFinished finished = {}) {
        return discover_net_nothrow(config, std::move(callback), std::move(filter), std::move(finished)).unwrap();
    }
    static Channel open(const Endpoint& ep) {
        return open_nothrow(ep).unwrap();
    }
    static std::vector<ALLBlueDevice> devices(Transport transport = Transport::All, DevicePredicate filter = {}) {
        return devices_nothrow(transport, std::move(filter)).unwrap();
    }
    static DiscoverSubscription discover(Transport transport, DeviceCallback on_device, DevicePredicate filter, bool interactive) {
        return discover_nothrow(transport, std::move(on_device), std::move(filter), interactive).unwrap();
    }
    static DiscoverSubscription discover(Transport transport, DeviceCallback on_device, DevicePredicate filter = {}) {
        return discover_nothrow(transport, std::move(on_device), std::move(filter)).unwrap();
    }
#endif
};
}

#include "access_impl.hpp"
