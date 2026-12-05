#pragma once

#include "endpoint.hpp"
#include "open_control.hpp"

namespace allblue {
enum class Transport { All, Ble, Classic, Usb, Serial, Net };
enum class AccessStatus : int32_t {
    Ready = ALLBLUE_ACCESS_READY, PermissionNeeded = ALLBLUE_ACCESS_PERMISSION_NEEDED,
    SelectionNeeded = ALLBLUE_ACCESS_SELECTION_NEEDED, PairingNeeded = ALLBLUE_ACCESS_PAIRING_NEEDED,
    PoweredOff = ALLBLUE_ACCESS_POWERED_OFF, Denied = ALLBLUE_ACCESS_DENIED,
    Unsupported = ALLBLUE_ACCESS_UNSUPPORTED, RequiresOperation = ALLBLUE_ACCESS_REQUIRES_OPERATION,
    Unknown = ALLBLUE_ACCESS_UNKNOWN, Cancelled = ALLBLUE_ACCESS_CANCELLED, Timeout = ALLBLUE_ACCESS_TIMEOUT,
    MissingConfiguration = ALLBLUE_ACCESS_MISSING_CONFIGURATION, Unavailable = ALLBLUE_ACCESS_UNAVAILABLE
};
enum class PairingChallengeKind { RequestPin = 1, Confirm = 2, DisplayPin = 3 };
struct PairingChallenge {
    PairingChallengeKind kind;
    std::string device_id;
    std::optional<std::string> display_pin;
    std::optional<uint32_t> passkey;
};
struct PairingResponse {
    enum class Kind { Reject, Accept, Pin, Cancel };
    Kind kind;
    std::string value{};
    static PairingResponse pin(std::string value) { return {Kind::Pin, std::move(value)}; }
    static PairingResponse accept() { return {Kind::Accept}; }
    static PairingResponse reject() { return {Kind::Reject}; }
    static PairingResponse cancel() { return {Kind::Cancel}; }
};
using PairingHandler = std::function<PairingResponse(const PairingChallenge&)>;

class AccessRequest {
    friend class ALLBlue;
    int32_t operation_;
    Transport transport_;
    std::optional<Endpoint> endpoint_;
    PairingHandler challenge_;
    AccessRequest(int32_t operation, Transport transport, std::optional<Endpoint> ep, PairingHandler handler = {})
        : operation_(operation), transport_(transport), endpoint_(std::move(ep)), challenge_(std::move(handler)) {}
public:
    static AccessRequest discover(Transport t) { return {ALLBLUE_ACCESS_DISCOVER, t, {}}; }
    static AccessRequest local_network() { return {ALLBLUE_ACCESS_LOCAL_NETWORK, Transport::All, std::nullopt}; }
    static AccessRequest open(Endpoint ep) { return {ALLBLUE_ACCESS_OPEN, Transport::All, std::move(ep)}; }
    static AccessRequest select(Endpoint ep) { return {ALLBLUE_ACCESS_SELECT, Transport::All, std::move(ep)}; }
    static AccessRequest pair(ClassicEndpoint ep, PairingHandler handler = {}) {
        return {ALLBLUE_ACCESS_PAIR, Transport::Classic, std::move(ep), std::move(handler)};
    }
};

struct OpenOptions {
    bool interactive = false;
    std::optional<OpenRetry> retry{};
    const OpenControl* control = nullptr;
};

class PreparedEndpoint {
    friend class ALLBlue;
    std::shared_ptr<allblue_access_result_t> receipt_;
    std::shared_ptr<detail::FlowBox> flow_;
    std::optional<CustomEndpoint> custom_;
public:
    // The returned C descriptor is borrowed for the lifetime of this endpoint.
    const allblue_endpoint_t* native() const noexcept {
        return receipt_ ? allblue_access_result_endpoint(receipt_.get()) : nullptr;
    }
    explicit operator bool() const noexcept { return custom_.has_value() || native() != nullptr; }
};

class AccessResult {
    friend class ALLBlue;
    PreparedEndpoint endpoint_;
public:
    AccessStatus status = AccessStatus::Unknown;
    std::optional<std::string> message;
    PreparedEndpoint endpoint() const { return endpoint_; }
};
}
