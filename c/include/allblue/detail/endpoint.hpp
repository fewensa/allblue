#pragma once

#include "net_endpoint.hpp"

namespace allblue {
enum class BleServiceSelectionOrder { Auto, DeclarationOrder };
enum class ZeroLengthInPolicy { Ignore, EmitEmptyPacket, CloseStream };
enum class BleProfile { Auto, IvtFf00, FscUart, Custom = 1000 };
enum class UsbBackend { Auto, UsbPrint, WinUsb, Libusb };
enum class SerialParity : uint8_t { None, Odd, Even };
enum class SerialFlowControl : uint8_t { None, RtsCts, XonXoff };

namespace detail {
inline const char* borrowed(const std::string& value) {
    return value.empty() ? nullptr : value.c_str();
}
}

struct BleUuidMatch {
    enum class Kind { Exact, Prefix, Pattern };
    Kind kind;
    std::string value;
    static BleUuidMatch exact(std::string v) { return {Kind::Exact, std::move(v)}; }
    static BleUuidMatch prefix(std::string v) { return {Kind::Prefix, std::move(v)}; }
    static BleUuidMatch pattern(std::string v) { return {Kind::Pattern, std::move(v)}; }
};
struct BleProfileCandidate {
    BleUuidMatch service, write;
    std::optional<BleUuidMatch> notify{}, flow{};
};

class BleEndpoint {
    friend class ALLBlue;
    std::string id_, service_, write_, notify_, flow_uuid_;
    std::optional<CustomFlowConfig> flow_;
    allblue_ble_open_opts_t opts_{};
    detail::Milliseconds timeout_{0}, stall_{0}, delay_{0};
    std::vector<BleProfileCandidate> candidates_;

    Result<void> with_options(std::unique_ptr<detail::FlowBox>& flow, const detail::EndpointOperation& operation) const {
        auto opts = opts_;
        opts.struct_size = sizeof(opts);
        if (!detail::valid_timeout(timeout_)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid open timeout");
        opts.connect_timeout_ms = static_cast<uint32_t>(timeout_.count());
        if (!detail::valid_timeout(stall_) || !detail::valid_timeout(delay_)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid BLE write timing");
        opts.write_stall_timeout_ms = static_cast<uint32_t>(stall_.count());
        opts.inter_chunk_delay_ms = static_cast<uint32_t>(delay_.count());
        std::vector<allblue_ble_profile_candidate_t> candidates;
        auto native = [](const BleUuidMatch& s) { return allblue_ble_uuid_match_t{static_cast<int32_t>(s.kind), s.value.c_str()}; };
        for (const auto& c : candidates_) {
            if (c.service.value.find('\0') != std::string::npos || c.write.value.find('\0') != std::string::npos ||
                (c.notify && c.notify->value.find('\0') != std::string::npos) || (c.flow && c.flow->value.find('\0') != std::string::npos))
                return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Embedded NUL in UUID selector");
            candidates.push_back({native(c.service), native(c.write), c.notify ? native(*c.notify) : allblue_ble_uuid_match_t{},
                c.flow ? native(*c.flow) : allblue_ble_uuid_match_t{}});
        }
        opts.profile_candidates = candidates.data();
        opts.profile_candidate_count = candidates.size();
        opts.device_id = id_.c_str();
        opts.service_uuid = detail::borrowed(service_);
        opts.write_uuid = detail::borrowed(write_);
        opts.notify_uuid = detail::borrowed(notify_);
        opts.flow_uuid = detail::borrowed(flow_uuid_);
        if (flow_) {
            if (!flow_->parse) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Missing flow parser");
            flow = std::make_unique<detail::FlowBox>(*flow_);
            opts.custom_flow = &flow->native;
        }
        return operation({sizeof(allblue_endpoint_t), 1, &opts});
    }
public:
    explicit BleEndpoint(std::string id) : id_(std::move(id)) { opts_.write_with_response = -1; }
    BleEndpoint& profile_candidates(std::vector<BleProfileCandidate> value) { candidates_ = std::move(value); return *this; }
    BleEndpoint& inter_chunk_delay(detail::Milliseconds value) { delay_ = value; return *this; }
    BleEndpoint& write_stall_timeout(detail::Milliseconds value) { stall_ = value; return *this; }
    BleEndpoint& ivt_fallback_on_credit_timeout(bool value) { opts_.ivt_fallback_on_credit_timeout = value; return *this; }
    BleEndpoint& preferred_mtu(uint16_t mtu) { opts_.preferred_mtu = mtu; return *this; }
    BleEndpoint& service_selection_order(BleServiceSelectionOrder order) { opts_.service_selection_order = static_cast<size_t>(order); return *this; }
    BleEndpoint& profile(BleProfile value) { opts_.profile = static_cast<int32_t>(value); return *this; }
    BleEndpoint& write_mode(WriteMode value) { opts_.write_mode = static_cast<int32_t>(value); return *this; }
    BleEndpoint& override_chunk_size(size_t value) { opts_.override_chunk_size = value; return *this; }
    BleEndpoint& write_with_response(int32_t value) { opts_.write_with_response = value; return *this; }
    BleEndpoint& ring_capacity(size_t value) { opts_.ring_capacity = value; return *this; }
    BleEndpoint& connect_timeout(detail::Milliseconds timeout) { timeout_ = timeout; return *this; }
    BleEndpoint& custom_uuids(std::string service, std::string write, std::string notify = {}, std::string flow = {}) {
        service_ = std::move(service);
        write_ = std::move(write);
        notify_ = std::move(notify);
        flow_uuid_ = std::move(flow);
        return profile(BleProfile::Custom);
    }
    BleEndpoint& custom_flow(CustomFlowConfig config) { flow_ = std::move(config); return *this; }
};

class ClassicEndpoint {
    friend class ALLBlue;
    std::string id_, uuid_, protocol_;
    allblue_classic_open_opts_t opts_{};
    detail::Milliseconds timeout_{0};

    Result<void> with_options(std::unique_ptr<detail::FlowBox>&, const detail::EndpointOperation& operation) const {
        auto opts = opts_;
        opts.struct_size = sizeof(opts);
        if (!detail::valid_timeout(timeout_)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid open timeout");
        opts.connect_timeout_ms = static_cast<uint32_t>(timeout_.count());
        opts.device_id = id_.c_str();
        opts.spp_uuid = detail::borrowed(uuid_);
        opts.mfi_protocol = detail::borrowed(protocol_);
        return operation({sizeof(allblue_endpoint_t), 2, &opts});
    }
public:
    explicit ClassicEndpoint(std::string id) : id_(std::move(id)) { opts_.secure = 1; }
    ClassicEndpoint& rfcomm_channel(uint8_t channel) { opts_.rfcomm_channel = channel; return *this; }
    ClassicEndpoint& secure(bool value) { opts_.secure = value; return *this; }
    ClassicEndpoint& overflow_policy(OverflowPolicy value) { opts_.overflow_policy = static_cast<size_t>(value); return *this; }
    ClassicEndpoint& ring_capacity(size_t value) { opts_.ring_capacity = value; return *this; }
    ClassicEndpoint& connect_timeout(detail::Milliseconds timeout) { timeout_ = timeout; return *this; }
    static ClassicEndpoint spp(std::string id) { return ClassicEndpoint(std::move(id)); }
    static ClassicEndpoint mfi(std::string id, std::string protocol) {
        ClassicEndpoint ep(std::move(id));
        ep.protocol_ = std::move(protocol);
        return ep;
    }
    ClassicEndpoint& spp_uuid(std::string uuid) { uuid_ = std::move(uuid); return *this; }
};

class UsbEndpoint {
    friend class ALLBlue;
    std::string serial_, id_;
    allblue_usb_open_opts_t opts_{};
    detail::Milliseconds timeout_{0};

    Result<void> with_options(std::unique_ptr<detail::FlowBox>&, const detail::EndpointOperation& operation) const {
        auto opts = opts_;
        opts.struct_size = sizeof(opts);
        if (!detail::valid_timeout(timeout_)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid open timeout");
        opts.open_timeout_ms = static_cast<uint32_t>(timeout_.count());
        opts.device_id = detail::borrowed(id_);
        opts.serial_number = detail::borrowed(serial_);
        return operation({sizeof(allblue_endpoint_t), 3, &opts});
    }
public:
    UsbEndpoint(uint16_t vid, uint16_t pid) {
        opts_.vid = vid;
        opts_.pid = pid;
        opts_.android_fd = opts_.interface_number = opts_.in_endpoint = opts_.out_endpoint = -1;
    }
    UsbEndpoint& zero_length_in_policy(ZeroLengthInPolicy value) { opts_.zero_length_in_policy = static_cast<size_t>(value); return *this; }
    UsbEndpoint& device_id(std::string id) { id_ = std::move(id); return *this; }
    UsbEndpoint& configuration_value(uint8_t value) {
        opts_.has_configuration_value = 1;
        opts_.configuration_value = value;
        return *this;
    }
    UsbEndpoint& alternate_setting(uint8_t value) {
        opts_.has_alternate_setting = 1;
        opts_.alternate_setting = value;
        return *this;
    }
    UsbEndpoint& detach_kernel_driver(bool value) { opts_.detach_kernel_driver = value ? 1 : -1; return *this; }
    UsbEndpoint& backend(UsbBackend value) { opts_.backend = static_cast<int32_t>(value); return *this; }
    UsbEndpoint& interface_number(int32_t value) { opts_.interface_number = value; return *this; }
    UsbEndpoint& android_fd(int32_t value) { opts_.android_fd = value; return *this; }
    UsbEndpoint& ring_capacity(size_t value) { opts_.ring_capacity = value; return *this; }
    UsbEndpoint& open_timeout(detail::Milliseconds timeout) { timeout_ = timeout; return *this; }
    UsbEndpoint& serial_number(std::string serial) { serial_ = std::move(serial); return *this; }
    UsbEndpoint& endpoints(int32_t in, int32_t out) {
        opts_.in_endpoint = in;
        opts_.out_endpoint = out;
        return *this;
    }
};

class SerialEndpoint {
    friend class ALLBlue;
    std::string path_;
    allblue_serial_open_opts_t opts_{};

    Result<void> with_options(std::unique_ptr<detail::FlowBox>&, const detail::EndpointOperation& operation) const {
        auto opts = opts_;
        opts.struct_size = sizeof(opts);
        opts.path = path_.c_str();
        return operation({sizeof(allblue_endpoint_t), 4, &opts});
    }
public:
    explicit SerialEndpoint(std::string path, uint32_t baud = 115200) : path_(std::move(path)) {
        opts_.baud_rate = baud;
        opts_.android_fd = -1;
    }
    SerialEndpoint& data_bits(uint8_t value) { opts_.data_bits = value; return *this; }
    SerialEndpoint& parity(SerialParity value) { opts_.parity = static_cast<uint8_t>(value); return *this; }
    SerialEndpoint& stop_bits(uint8_t value) { opts_.stop_bits = value; return *this; }
    SerialEndpoint& flow_control(SerialFlowControl value) { opts_.flow_control = static_cast<uint8_t>(value); return *this; }
    SerialEndpoint& ring_capacity(size_t value) { opts_.ring_capacity = value; return *this; }
    SerialEndpoint& android_fd(int32_t fd, uint16_t vid, uint16_t pid) {
        opts_.android_fd = fd;
        opts_.vid = vid;
        opts_.pid = pid;
        return *this;
    }
};

enum class DriverOwnership : int32_t { Borrowed = ALLBLUE_DRIVER_BORROWED, Transferred = ALLBLUE_DRIVER_TRANSFERRED };
class CustomEndpoint {
    friend class ALLBlue;
    std::variant<allblue_custom_driver_vtable_t, allblue_custom_driver_v2_t> table_;
    size_t capacity_;
    WriteMode mode_;
    DriverOwnership ownership_;
    bool has_ble() const noexcept {
        auto* v2 = std::get_if<allblue_custom_driver_v2_t>(&table_);
        return v2 && v2->gatt;
    }
    Result<void> open(allblue_channel_t** out, std::unique_ptr<detail::FlowBox>&) const {
        if (const auto* legacy = std::get_if<allblue_custom_driver_vtable_t>(&table_))
            return detail::checked(allblue_open_custom(legacy, capacity_, static_cast<int32_t>(mode_), out));
        return detail::checked(allblue_open_custom_v2(&std::get<allblue_custom_driver_v2_t>(table_),
            static_cast<int32_t>(ownership_), capacity_, static_cast<int32_t>(mode_), out));
    }
public:
    explicit CustomEndpoint(allblue_custom_driver_vtable_t table, size_t capacity = 0,
                            WriteMode mode = WriteMode::Default)
        : table_(table), capacity_(capacity), mode_(mode), ownership_(DriverOwnership::Transferred) {
        std::get<allblue_custom_driver_vtable_t>(table_).struct_size = sizeof(table);
    }
    explicit CustomEndpoint(allblue_custom_driver_v2_t table, DriverOwnership ownership = DriverOwnership::Borrowed,
                            size_t capacity = 0, WriteMode mode = WriteMode::Default)
        : table_(table), capacity_(capacity), mode_(mode), ownership_(ownership) {
        std::get<allblue_custom_driver_v2_t>(table_).struct_size = sizeof(table);
    }
};

using Endpoint = std::variant<BleEndpoint, ClassicEndpoint, UsbEndpoint, SerialEndpoint, CustomEndpoint, TcpEndpoint, UdpEndpoint>;
} // namespace allblue
