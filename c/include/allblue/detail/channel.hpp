#pragma once

#include "ble.hpp"

namespace allblue {
class Channel {
    friend class ALLBlue;
    std::shared_ptr<detail::ChannelHandle> handle_;
    explicit Channel(std::shared_ptr<detail::ChannelHandle> handle) : handle_(std::move(handle)) {}
    allblue_channel_t* raw() const { return handle_ ? handle_->raw : nullptr; }

    Result<void> replace_flow(std::unique_ptr<detail::FlowBox> next) noexcept {
        auto keep = handle_;
        if (!keep) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Missing channel");
        // Never block a parser reentering while another setter drains it.
        if (keep->updating.test_and_set()) return detail::failure(ALLBLUE_ERR_BUSY, "Flow update in progress");
        auto status = allblue_channel_set_custom_flow(keep->raw, next ? &next->native : nullptr);
        auto result = detail::checked(status);
        if (result.ok()) {
            keep->flow.swap(next);
            keep->prepared_flow.reset();
        }
        keep->updating.clear();
        return result;
    }
public:
    std::optional<BleChannel> ble() const noexcept {
        if (!handle_ || !handle_->is_ble) return {};
        return BleChannel(handle_);
    }
    Channel() = default;
    Channel(Channel&&) noexcept = default;
    Channel& operator=(Channel&& other) noexcept {
        if (this != &other) {
            close_nothrow();
            handle_ = std::move(other.handle_);
        }
        return *this;
    }
    ~Channel() { close_nothrow(); }

    ConnectionState state() const noexcept { return static_cast<ConnectionState>(allblue_channel_state(raw())); }
    Result<std::optional<DisconnectReason>> disconnect_reason_nothrow() const noexcept {
        int32_t kind = ALLBLUE_DISCONNECT_NONE;
        auto status = allblue_channel_disconnect_reason(raw(), &kind);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        if (kind == ALLBLUE_DISCONNECT_NONE) return std::optional<DisconnectReason>{};
        DisconnectReason reason{static_cast<DisconnectKind>(kind), std::nullopt};
        status = allblue_channel_disconnect_diagnostic(raw());
        if (status != ALLBLUE_OK) reason.diagnostic = detail::failure(status, allblue_last_error_message());
        return std::optional<DisconnectReason>{std::move(reason)};
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    std::optional<DisconnectReason> disconnect_reason() const { return disconnect_reason_nothrow().unwrap(); }
#endif
    size_t max_packet_size() const noexcept { return allblue_channel_max_packet_size(raw()); }
    Result<allblue_net_info_t> net_info_nothrow() const noexcept {
        allblue_net_info_t info{};
        auto status = allblue_channel_net_info(raw(), &info);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return info;
    }
    Result<ConnectionState> state_nothrow() const noexcept { return state(); }
    Result<size_t> max_packet_size_nothrow() const noexcept { return max_packet_size(); }

    Result<void> write_nothrow(const uint8_t* data, size_t len, WriteMode mode = WriteMode::Default) noexcept {
        auto keep = handle_;
        return detail::checked(allblue_channel_write(raw(), data, len, static_cast<int32_t>(mode)));
    }
    Result<void> write_nothrow(const std::vector<uint8_t>& data, WriteMode mode = WriteMode::Default) noexcept {
        return write_nothrow(data.data(), data.size(), mode);
    }
    Result<WriteReport> write_report_nothrow(const std::vector<uint8_t>& data, SubmittedCallback submitted = {},
                                              WriteMode mode = WriteMode::Default) noexcept {
        auto keep = handle_;
        return detail::attempt([&]() -> Result<WriteReport> {
            detail::CallbackPin<SubmittedCallback> pin(std::move(submitted));
            allblue_write_report_t out{};
            out.struct_size = sizeof(out);
            auto status = allblue_channel_write_report_v2(raw(), data.data(), data.size(), static_cast<int32_t>(mode),
                [](void* ctx) noexcept { detail::callback<SubmittedCallback>(ctx, [](auto& fn) { if (fn) fn(); }); },
                pin.context(), &out);
            if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
            WriteReport report{static_cast<WriteOutcome>(out.outcome), static_cast<WriteConfirmation>(out.confirmation),
                out.confirmed_bytes, {}, out.unsubmitted_bytes, out.observes_submission != 0, {}};
            if (out.submitted_unknown_bytes != SIZE_MAX) report.submitted_unknown_bytes = out.submitted_unknown_bytes;
            if (out.status != ALLBLUE_OK) report.error = detail::failure(out.status, allblue_last_error_message());
            return report;
        });
    }
    Result<void> cancel_writes_nothrow() noexcept { return detail::checked(allblue_channel_cancel_writes(raw())); }
    Result<size_t> read_nothrow(uint8_t* buf, size_t cap, detail::Milliseconds timeout = detail::Milliseconds{2000}) noexcept {
        if (!detail::valid_timeout(timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid timeout");
        size_t count = 0;
        auto status = allblue_channel_read(raw(), buf, cap, static_cast<uint32_t>(timeout.count()), &count);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return count;
    }
    Result<std::vector<uint8_t>> read_nothrow(size_t cap, detail::Milliseconds timeout = detail::Milliseconds{2000}) noexcept {
        return detail::read_bytes(cap, [&](auto buf, auto n) { return read_nothrow(buf, n, timeout); });
    }
    Result<void> write_characteristic_nothrow(const char* characteristic, std::optional<bool> response,
                                             const uint8_t* data, size_t len, WriteMode mode = WriteMode::Default) noexcept {
        auto keep = handle_;
        return detail::checked(allblue_ble_write_characteristic(raw(), characteristic, response ? static_cast<int>(*response) : -1,
                                                                static_cast<int>(mode), data, len));
    }
    Result<void> terminal_error_nothrow() const noexcept { return detail::checked(allblue_channel_terminal_error(raw())); }

    Result<size_t> read_characteristic_nothrow(const char* service, const char* characteristic,
                                              uint8_t* buf, size_t cap, detail::Milliseconds timeout) noexcept {
        if (!detail::valid_timeout(timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid timeout");
        size_t count = 0;
        auto status = allblue_ble_read_characteristic(raw(), service, characteristic, buf, cap,
                                                       static_cast<uint32_t>(timeout.count()), &count);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return count;
    }
    Result<void> read_exact_nothrow(uint8_t* buf, size_t len, detail::Milliseconds timeout) noexcept {
        if (!detail::valid_timeout(timeout)) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Invalid timeout");
        return detail::checked(allblue_channel_read_exact(raw(), buf, len, static_cast<uint32_t>(timeout.count())));
    }
    Result<std::vector<uint8_t>> read_exact_nothrow(size_t len, detail::Milliseconds timeout) noexcept {
        return detail::read_bytes(len, [&](auto buf, size_t n) -> Result<size_t> {
            auto result = read_exact_nothrow(buf, n, timeout);
            if (!result.ok()) return result.error();
            return n;
        });
    }
    Result<size_t> try_read_nothrow(uint8_t* buf, size_t cap) noexcept {
        size_t count = 0;
        auto status = allblue_channel_try_read(raw(), buf, cap, &count);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return count;
    }
    Result<std::vector<uint8_t>> try_read_nothrow(size_t cap) noexcept {
        return detail::read_bytes(cap, [&](auto buf, auto n) { return try_read_nothrow(buf, n); });
    }
    Result<void> clear_read_buffer_nothrow() noexcept {
        return detail::checked(allblue_channel_clear_read_buffer(raw()));
    }
    Result<WatchSubscription> watch_nothrow(DataCallback cb) noexcept {
        return detail::watch_channel(handle_, std::move(cb), [](auto ch, void* ctx, auto id) {
            return allblue_channel_watch(ch, [](const uint8_t* p, size_t n, void* context) noexcept {
                detail::callback<DataCallback>(context, [&](auto& fn) { fn(p, n); });
            }, ctx, id);
        });
    }
    Result<WatchSubscription> watch_packets_nothrow(PacketCallback cb) noexcept {
        return detail::watch_channel(handle_, std::move(cb), [](auto ch, void* ctx, auto id) {
            return allblue_channel_watch_packets(ch, [](const uint8_t* p, size_t n, const char* service,
                                                       const char* characteristic, void* context) noexcept {
                detail::callback<PacketCallback>(context, [&](auto& fn) { fn(p, n, service, characteristic); });
            }, ctx, id);
        });
    }
    Result<WatchSubscription> watch_packet_details_nothrow(PacketDetailCallback cb) noexcept {
        return detail::watch_channel(handle_, std::move(cb), [](auto ch, void* ctx, auto id) {
            return allblue_channel_watch_packet_details(ch, [](const allblue_packet_detail_t* packet, void* context) noexcept {
                detail::callback<PacketDetailCallback>(context, [&](auto& fn) { fn(*packet); });
            }, ctx, id);
        });
    }
    Result<WatchSubscription> watch_state_nothrow(StateCallback cb) noexcept {
        return detail::watch_channel(handle_, std::move(cb), [](auto ch, void* ctx, auto id) {
            return allblue_channel_watch_state(ch, [](int32_t state, void* context) noexcept {
                detail::callback<StateCallback>(context, [&](auto& fn) { fn(static_cast<ConnectionState>(state)); });
            }, ctx, id);
        });
    }
    Result<void> set_custom_flow_nothrow(CustomFlowConfig flow) noexcept {
        if (!flow.parse) return detail::failure(ALLBLUE_ERR_INVALID_ARG, "Missing flow parser");
        return detail::attempt([&]() -> Result<void> {
            return replace_flow(std::make_unique<detail::FlowBox>(std::move(flow)));
        });
    }
    Result<void> set_custom_flow_nothrow(std::nullptr_t) noexcept {
        return replace_flow(nullptr);
    }
    Result<void> close_nothrow() noexcept {
        auto keep = handle_;
        if (!keep) return {};
        auto result = detail::checked(allblue_channel_close(keep->raw));
        // A concurrent replacement owns its box until its own native call returns.
        if (!keep->updating.test_and_set()) {
            auto retired = std::move(keep->flow);
            keep->updating.clear();
        }
        return result;
    }

#ifdef ALLBLUE_HAS_EXCEPTIONS
    allblue_net_info_t net_info() const { return net_info_nothrow().unwrap(); }
    WriteReport write_report(const std::vector<uint8_t>& data, SubmittedCallback submitted = {}, WriteMode mode = WriteMode::Default) {
        return write_report_nothrow(data, std::move(submitted), mode).unwrap();
    }
    void cancel_writes() { cancel_writes_nothrow().unwrap(); }
    void write(const uint8_t* data, size_t len, WriteMode mode = WriteMode::Default) {
        return write_nothrow(data, len, mode).unwrap();
    }
    void write(const std::vector<uint8_t>& data, WriteMode mode = WriteMode::Default) {
        return write_nothrow(data, mode).unwrap();
    }
    size_t read(uint8_t* buf, size_t cap, detail::Milliseconds timeout = detail::Milliseconds{2000}) {
        return read_nothrow(buf, cap, timeout).unwrap();
    }
    std::vector<uint8_t> read(size_t cap, detail::Milliseconds timeout = detail::Milliseconds{2000}) {
        return read_nothrow(cap, timeout).unwrap();
    }
    size_t read_characteristic(const char* service, const char* characteristic,
                               uint8_t* buf, size_t cap, detail::Milliseconds timeout) {
        return read_characteristic_nothrow(service, characteristic, buf, cap, timeout).unwrap();
    }
    void read_exact(uint8_t* buf, size_t len, detail::Milliseconds timeout) {
        return read_exact_nothrow(buf, len, timeout).unwrap();
    }
    std::vector<uint8_t> read_exact(size_t len, detail::Milliseconds timeout) {
        return read_exact_nothrow(len, timeout).unwrap();
    }
    size_t try_read(uint8_t* buf, size_t cap) {
        return try_read_nothrow(buf, cap).unwrap();
    }
    std::vector<uint8_t> try_read(size_t cap) {
        return try_read_nothrow(cap).unwrap();
    }
    void clear_read_buffer() {
        return clear_read_buffer_nothrow().unwrap();
    }
    WatchSubscription watch(DataCallback cb) {
        return watch_nothrow(std::move(cb)).unwrap();
    }
    void write_characteristic(const char* characteristic, std::optional<bool> response, const uint8_t* data, size_t len, WriteMode mode = WriteMode::Default) {
        write_characteristic_nothrow(characteristic, response, data, len, mode).unwrap();
    }
    WatchSubscription watch_packet_details(PacketDetailCallback cb) { return watch_packet_details_nothrow(std::move(cb)).unwrap(); }
    WatchSubscription watch_packets(PacketCallback cb) { return watch_packets_nothrow(std::move(cb)).unwrap(); }
    WatchSubscription watch_state(StateCallback cb) {
        return watch_state_nothrow(std::move(cb)).unwrap();
    }
    void set_custom_flow(CustomFlowConfig flow) {
        return set_custom_flow_nothrow(std::move(flow)).unwrap();
    }
    void set_custom_flow(std::nullptr_t) {
        return set_custom_flow_nothrow(nullptr).unwrap();
    }
    void close() {
        return close_nothrow().unwrap();
    }
#endif
};
}
