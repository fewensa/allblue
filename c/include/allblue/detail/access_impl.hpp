#pragma once

#include <cstring>

namespace allblue {
namespace detail {
inline int32_t pairing_reply(int32_t kind, const char* id, const char* pin, int32_t passkey,
                             char* out, size_t capacity, void* context) noexcept {
    int32_t reply = ALLBLUE_ERR_CANCELLED;
    callback<PairingHandler>(context, [&](auto& handler) {
        auto result = handler({static_cast<PairingChallengeKind>(kind), id, optional_string(pin),
            passkey >= 0 ? std::optional<uint32_t>(static_cast<uint32_t>(passkey)) : std::nullopt});
        switch (result.kind) {
        case PairingResponse::Kind::Reject: reply = 0; break;
        case PairingResponse::Kind::Accept: reply = 1; break;
        case PairingResponse::Kind::Cancel: break;
        case PairingResponse::Kind::Pin:
            if (kind != 1 || result.value.empty() || !out || result.value.size() >= capacity ||
                result.value.find('\0') != std::string::npos) {
                reply = ALLBLUE_ERR_INVALID_ARG;
                break;
            }
            std::memcpy(out, result.value.c_str(), result.value.size() + 1);
            reply = 2;
            break;
        }
    });
    return reply;
}

template<class Run>
Result<Channel> with_open_control(const OpenOptions& options, Run run) {
    if (options.control) {
        if (options.retry) return failure(ALLBLUE_ERR_INVALID_ARG, "Retry belongs to the supplied open control");
        return run(*options.control);
    }
    auto control = OpenControl::create_nothrow(options.retry);
    if (!control.ok()) return control.error();
    return run(control.value());
}
}

inline Result<AccessResult> ALLBlue::access(const AccessRequest& input, bool interactive, const OpenControl* control) noexcept {
    return detail::attempt([&]() -> Result<AccessResult> {
        AccessResult result;
        allblue_access_request_t req{};
        req.struct_size = sizeof(req);
        req.operation = input.operation_;
        req.transport = static_cast<int32_t>(input.transport_);
        req.control = control ? control->native() : nullptr;
        std::optional<detail::CallbackPin<PairingHandler>> callback;
        if (interactive && input.challenge_) {
            callback.emplace(input.challenge_);
            req.challenge = detail::pairing_reply;
            req.user_data = callback->context();
        }
        auto submit = [&](const allblue_endpoint_t* target) -> Result<void> {
            req.endpoint = target;
            allblue_access_result_t* raw = nullptr;
            auto status = interactive ? allblue_request_access(&req, &raw) : allblue_access_status(&req, &raw);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            result.endpoint_.receipt_.reset(raw, allblue_access_result_free);
            result.status = static_cast<AccessStatus>(allblue_access_result_status(raw));
            result.message = detail::optional_string(allblue_access_result_message(raw));
            return {};
        };
        std::unique_ptr<detail::FlowBox> flow;
        Result<void> checked;
        if (!input.endpoint_) {
            checked = submit(nullptr);
        } else if (auto* custom = std::get_if<CustomEndpoint>(&*input.endpoint_)) {
            if (control) {
                auto remaining = control->remaining_ms_nothrow();
                if (!remaining.ok()) {
                    if (remaining.error().status == Status::Timeout) result.status = AccessStatus::Timeout;
                    else if (remaining.error().status == Status::Cancelled) result.status = AccessStatus::Cancelled;
                    else return remaining.error();
                    return result;
                }
            }
            if (input.operation_ == ALLBLUE_ACCESS_OPEN) {
                result.status = AccessStatus::Ready;
                result.endpoint_.custom_ = *custom;
            } else {
                result.status = AccessStatus::Unsupported;
            }
        } else {
            checked = std::visit([&](auto& ep) -> Result<void> {
                if constexpr (std::is_same_v<std::decay_t<decltype(ep)>, CustomEndpoint>) {
                    return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Expected native endpoint");
                } else {
                    return ep.with_options(flow, [&](const auto& target) { return submit(&target); });
                }
            }, *input.endpoint_);
        }
        if (!checked.ok()) return checked.error();
        result.endpoint_.flow_ = std::move(flow);
        return result;
    });
}

inline Result<Channel> ALLBlue::open_nothrow(const Endpoint& endpoint, const OpenOptions& options) noexcept {
    return detail::attempt([&] {
        return detail::with_open_control(options, [&](const OpenControl& control) -> Result<Channel> {
            auto h = std::make_shared<detail::ChannelHandle>();
            auto opened = std::visit([&](auto& ep) -> Result<void> {
                if constexpr (std::is_same_v<std::decay_t<decltype(ep)>, CustomEndpoint>) {
                    auto remaining = control.remaining_ms_nothrow();
                    if (!remaining.ok()) return remaining.error();
                    auto opened = ep.open(&h->raw, h->flow);
                    if (!opened.ok()) return opened;
                    remaining = control.remaining_ms_nothrow();
                    if (!remaining.ok()) return remaining.error();
                    h->is_ble = ep.has_ble();
                    return {};
                } else {
                    const allblue_open_options_t raw{sizeof(raw), options.interactive, control.native()};
                    return ep.with_options(h->flow, [&](const auto& descriptor) {
                        h->is_ble = descriptor.kind == 1;
                        return detail::checked(allblue_open_with_options(&descriptor, &raw, &h->raw));
                    });
                }
            }, endpoint);
            if (!opened.ok()) return opened.error();
            return Channel(std::move(h));
        });
    });
}

inline Result<Channel> ALLBlue::open_nothrow(const PreparedEndpoint& endpoint, const OpenOptions& options) noexcept {
    return detail::attempt([&]() -> Result<Channel> {
        if (endpoint.custom_) return open_nothrow(Endpoint(*endpoint.custom_), options);
        const auto* ep = endpoint.native();
        if (!ep) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Access result contains no endpoint");
        return detail::with_open_control(options, [&](const OpenControl& control) -> Result<Channel> {
            auto h = std::make_shared<detail::ChannelHandle>();
            h->prepared_flow = endpoint.flow_;
            h->is_ble = ep->kind == 1;
            const allblue_open_options_t raw{sizeof(raw), options.interactive, control.native()};
            auto opened = detail::checked(allblue_open_with_options(ep, &raw, &h->raw));
            if (!opened.ok()) return opened.error();
            return Channel(std::move(h));
        });
    });
}
}
