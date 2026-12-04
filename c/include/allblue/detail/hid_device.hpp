#pragma once

#include <allblue/allblue_hid.h>
#include "flow.hpp"
#include "hid_discovery_state.hpp"
#include "hid_open_control.hpp"

namespace allblue::hid {
struct ALLBlueHidInfo {
    std::string id, path;
    uint16_t vid, pid, release_number, usage_page, usage;
    int32_t bus_type;
    std::optional<std::string> serial_number, manufacturer, product;
    size_t max_input_report_len, max_output_report_len, max_feature_report_len;
};
inline ALLBlueHidInfo info_from_native(const allblue_hid_info_t& v) {
    return {v.id ? v.id : "", v.path ? v.path : "", v.vid, v.pid, v.release_number, v.usage_page, v.usage,
            v.bus_type, detail::optional_string(v.serial_number), detail::optional_string(v.manufacturer),
            detail::optional_string(v.product), v.max_input_report_len, v.max_output_report_len,
            v.max_feature_report_len};
}
using HidReportSubscription = detail::Subscription<struct ReportTag>;
using HidWatchSubscription = HidReportSubscription;
using HidDiscoverSubscription = detail::Subscription<struct DiscoverTag>;
using HidPredicate = std::function<bool(const ALLBlueHidInfo&)>;
using HidDiscoveryCallback = std::function<void(const ALLBlueHidInfo&)>;
using HidReportCallback = std::function<void(uint8_t, const uint8_t*, size_t)>;
using ReportSize = std::pair<uint8_t, size_t>;
using InputReport = std::pair<uint8_t, std::vector<uint8_t>>;

class ALLBlueHidDevice {
    struct Handle {
        allblue_hid_device_t* raw = nullptr;
        ~Handle() { allblue_hid_free(raw); }
    };
    using Callbacks = detail::DiscoveryCallbacks<ALLBlueHidInfo, allblue_hid_info_t, info_from_native>;
    std::shared_ptr<Handle> handle_;
    explicit ALLBlueHidDevice(std::shared_ptr<Handle> handle) : handle_(std::move(handle)) {}
    allblue_hid_device_t* raw() const { return handle_ ? handle_->raw : nullptr; }
    static Error error(int32_t status) noexcept { return detail::failure(status, allblue_hid_last_error_message()); }
    static Result<void> checked(int32_t status) noexcept {
        if (status != ALLBLUE_HID_OK) return error(status);
        return {};
    }
    template<class Open>
    static Result<ALLBlueHidDevice> open_with(Open open) noexcept {
        return detail::attempt([&]() -> Result<ALLBlueHidDevice> {
            auto h = std::make_shared<Handle>();
            auto status = open(&h->raw);
            if (status != ALLBLUE_HID_OK) return error(status);
            return ALLBlueHidDevice(std::move(h));
        });
    }
public:
    ALLBlueHidDevice() = default;
    ALLBlueHidDevice(ALLBlueHidDevice&&) noexcept = default;
    ALLBlueHidDevice& operator=(ALLBlueHidDevice&& other) noexcept {
        if (this != &other) {
            close_nothrow();
            handle_ = std::move(other.handle_);
        }
        return *this;
    }
    ~ALLBlueHidDevice() { close_nothrow(); }

    static Result<ALLBlueHidDevice> open_nothrow(const std::string& id_or_path) noexcept {
        return open_with([&](auto out) { return allblue_hid_open(id_or_path.c_str(), out); });
    }
    static Result<ALLBlueHidDevice> open_nothrow(const ALLBlueHidInfo& info) noexcept {
        return open_nothrow(info.id.empty() ? info.path : info.id);
    }
    static Result<ALLBlueHidDevice> open_nothrow(const std::string& id, const HidOpenControl& control) noexcept {
        return open_with([&](auto out) { return allblue_hid_open_with_control(id.c_str(), control.native(), out); });
    }
    static Result<ALLBlueHidDevice> open_nothrow(const ALLBlueHidInfo& info, const HidOpenControl& control) noexcept {
        return open_nothrow(info.id.empty() ? info.path : info.id, control);
    }
    static Result<ALLBlueHidDevice> open_nothrow(const std::string& id, OpenRetry retry) noexcept {
        auto control = HidOpenControl::create_nothrow(retry);
        if (!control.ok()) return control.error();
        return open_nothrow(id, control.value());
    }
    static Result<ALLBlueHidDevice> open_nothrow(const ALLBlueHidInfo& info, OpenRetry retry) noexcept {
        return open_nothrow(info.id.empty() ? info.path : info.id, retry);
    }
    static Result<ALLBlueHidDevice> open_custom_nothrow(allblue_hid_custom_vtable_t table) noexcept {
        table.struct_size = sizeof(table);
        return open_with([&](auto out) { return allblue_hid_open_custom(&table, out); });
    }
    static Result<std::vector<ALLBlueHidInfo>> devices_nothrow(HidPredicate filter = {}) noexcept {
        return detail::attempt([&]() -> Result<std::vector<ALLBlueHidInfo>> {
            auto accept = filter ? Callbacks::accept : nullptr;
            detail::CallbackPin<Callbacks> pin({std::move(filter), {}});
            allblue_hid_info_t* list = nullptr;
            size_t count = 0;
            auto status = allblue_hid_devices(accept, pin.context(), &list, &count);
            if (status != ALLBLUE_HID_OK) return error(status);
            return detail::snapshot<ALLBlueHidInfo>(list, count, info_from_native, allblue_hid_devices_free);
        });
    }
    static Result<bool> is_discovering_nothrow() noexcept {
        return detail::attempt([]() -> Result<bool> {
            uint8_t active = 0;
            auto status = allblue_hid_is_discovering(&active);
            if (status != ALLBLUE_HID_OK) return error(status);
            return active != 0;
        });
    }
    static Result<HidDiscoveryStateWatcher> watch_discovery_state_nothrow() noexcept {
        return detail::attempt([]() -> Result<HidDiscoveryStateWatcher> {
            allblue_hid_discovery_state_watcher_t* watch = nullptr;
            auto status = allblue_hid_watch_discovery_state(&watch);
            if (status != ALLBLUE_HID_OK) return error(status);
            return HidDiscoveryStateWatcher(watch);
        });
    }
    static Result<HidDiscoverSubscription> discover_nothrow(HidDiscoveryCallback on_device, HidPredicate filter = {}) noexcept {
        return detail::discover<HidDiscoverSubscription, allblue_hid_discoverer_t>(
            Callbacks{std::move(filter), std::move(on_device)}, allblue_hid_discover,
            allblue_hid_discover_stop, allblue_hid_last_error_message);
    }
    Result<size_t> write_output_report_nothrow(uint8_t id, const uint8_t* bytes, size_t len) noexcept {
        auto keep = handle_;
        size_t written = 0;
        auto status = allblue_hid_write_output_report(raw(), id, bytes, len, &written);
        if (status != ALLBLUE_HID_OK) return error(status);
        return written;
    }
    Result<size_t> write_output_report_nothrow(uint8_t id, const std::vector<uint8_t>& bytes) noexcept {
        return write_output_report_nothrow(id, bytes.data(), bytes.size());
    }
    Result<WriteReport> write_output_report_tracked_nothrow(uint8_t id, const std::vector<uint8_t>& bytes,
                                                            SubmittedCallback submitted = {}) noexcept {
        return detail::attempt([&]() -> Result<WriteReport> {
            detail::CallbackPin<SubmittedCallback> pin(std::move(submitted));
            allblue_hid_prepared_write_t* ticket = nullptr;
            auto status = allblue_hid_prepare_output_write(raw(), &ticket);
            if (status != ALLBLUE_HID_OK) return error(status);
            std::unique_ptr<allblue_hid_prepared_write_t, decltype(&allblue_hid_prepared_write_free)>
                owner(ticket, allblue_hid_prepared_write_free);
            allblue_hid_write_report_t out{};
            out.struct_size = sizeof(out);
            status = allblue_hid_prepared_output_write_report(ticket, id, bytes.data(), bytes.size(),
                [](void* ctx) noexcept { detail::callback<SubmittedCallback>(ctx, [](auto& fn) { if (fn) fn(); }); },
                pin.context(), &out);
            if (status != ALLBLUE_HID_OK) return error(status);
            WriteReport report{static_cast<WriteOutcome>(out.outcome), static_cast<WriteConfirmation>(out.confirmation),
                out.confirmed_bytes, {}, out.unsubmitted_bytes, out.observes_submission != 0, {}};
            if (out.submitted_unknown_bytes != SIZE_MAX) report.submitted_unknown_bytes = out.submitted_unknown_bytes;
            if (out.status != ALLBLUE_HID_OK) report.error = error(out.status);
            return report;
        });
    }
    Result<void> cancel_writes_nothrow() noexcept { return checked(allblue_hid_cancel_writes(raw())); }
    Result<void> send_feature_report_nothrow(uint8_t id, const uint8_t* bytes, size_t len) noexcept {
        auto keep = handle_;
        return checked(allblue_hid_send_feature_report(raw(), id, bytes, len));
    }
    Result<void> send_feature_report_nothrow(uint8_t id, const std::vector<uint8_t>& bytes) noexcept {
        return send_feature_report_nothrow(id, bytes.data(), bytes.size());
    }
    Result<size_t> get_feature_report_nothrow(uint8_t id, uint8_t* bytes, size_t cap) noexcept {
        auto keep = handle_;
        size_t len = 0;
        auto status = allblue_hid_get_feature_report(raw(), id, bytes, cap, &len);
        if (status != ALLBLUE_HID_OK) return error(status);
        return len;
    }
    Result<std::vector<uint8_t>> get_feature_report_nothrow(uint8_t id, size_t cap) noexcept {
        return detail::read_bytes(cap, [&](auto buf, auto n) { return get_feature_report_nothrow(id, buf, n); });
    }
    Result<ReportSize> read_input_report_nothrow(uint8_t* bytes, size_t cap, detail::Milliseconds timeout) noexcept {
        ReportSize report{};
        auto status = allblue_hid_read_input_report(raw(), &report.first, bytes, cap, timeout.count(), &report.second);
        if (status != ALLBLUE_HID_OK) return error(status);
        return report;
    }
    Result<InputReport> read_input_report_nothrow(size_t cap, detail::Milliseconds timeout) noexcept {
        return detail::attempt([&]() -> Result<InputReport> {
            std::vector<uint8_t> bytes(cap);
            auto result = read_input_report_nothrow(bytes.data(), cap, timeout);
            if (!result.ok()) return result.error();
            auto [id, len] = result.value();
            bytes.resize(len);
            return InputReport{id, std::move(bytes)};
        });
    }
    Result<void> clear_read_buffer_nothrow() noexcept {
        return checked(allblue_hid_clear_read_buffer(raw()));
    }
    Result<HidReportSubscription> watch_input_reports_nothrow(HidReportCallback cb) noexcept {
        if (!cb || !handle_) return detail::failure(ALLBLUE_HID_ERR_INVALID_ARG, "Missing device or callback");
        return detail::attempt([&]() -> Result<HidReportSubscription> {
            auto pin = std::make_shared<detail::CallbackPin<HidReportCallback>>(std::move(cb));
            auto id = std::make_shared<uint64_t>(0);
            HidReportSubscription sub([h = handle_, pin, id] {
                if (*id) allblue_hid_unwatch(h->raw, *id);
                (void)pin;
            });
            auto status = allblue_hid_watch_input_reports(raw(), [](uint8_t report, const uint8_t* p,
                                                                   size_t n, void* ctx) noexcept {
                detail::callback<HidReportCallback>(ctx, [&](auto& fn) { fn(report, p, n); });
            }, pin->context(), id.get());
            if (status != ALLBLUE_HID_OK) return error(status);
            return sub;
        });
    }
    Result<void> close_nothrow() noexcept {
        auto keep = handle_;
        if (!keep) return {};
        return checked(allblue_hid_close(keep->raw));
    }

#ifdef ALLBLUE_HAS_EXCEPTIONS
    static ALLBlueHidDevice open(const std::string& id_or_path) {
        return open_nothrow(id_or_path).unwrap();
    }
    static ALLBlueHidDevice open(const ALLBlueHidInfo& info) {
        return open_nothrow(info).unwrap();
    }
    static ALLBlueHidDevice open(const std::string& id, const HidOpenControl& control) {
        return open_nothrow(id, control).unwrap();
    }
    static ALLBlueHidDevice open(const ALLBlueHidInfo& info, const HidOpenControl& control) {
        return open_nothrow(info, control).unwrap();
    }
    static ALLBlueHidDevice open(const std::string& id, OpenRetry retry) {
        return open_nothrow(id, retry).unwrap();
    }
    static ALLBlueHidDevice open(const ALLBlueHidInfo& info, OpenRetry retry) {
        return open_nothrow(info, retry).unwrap();
    }
    static ALLBlueHidDevice open_custom(allblue_hid_custom_vtable_t table) {
        return open_custom_nothrow(table).unwrap();
    }
    static std::vector<ALLBlueHidInfo> devices(HidPredicate filter = {}) {
        return devices_nothrow(std::move(filter)).unwrap();
    }
    static bool is_discovering() { return is_discovering_nothrow().unwrap(); }
    static HidDiscoveryStateWatcher watch_discovery_state() { return watch_discovery_state_nothrow().unwrap(); }
    static HidDiscoverSubscription discover(HidDiscoveryCallback on_device, HidPredicate filter = {}) {
        return discover_nothrow(std::move(on_device), std::move(filter)).unwrap();
    }
    size_t write_output_report(uint8_t id, const uint8_t* bytes, size_t len) {
        return write_output_report_nothrow(id, bytes, len).unwrap();
    }
    size_t write_output_report(uint8_t id, const std::vector<uint8_t>& bytes) {
        return write_output_report_nothrow(id, bytes).unwrap();
    }
    WriteReport write_output_report_tracked(uint8_t id, const std::vector<uint8_t>& bytes, SubmittedCallback submitted = {}) {
        return write_output_report_tracked_nothrow(id, bytes, std::move(submitted)).unwrap();
    }
    void cancel_writes() { cancel_writes_nothrow().unwrap(); }
    void send_feature_report(uint8_t id, const uint8_t* bytes, size_t len) {
        return send_feature_report_nothrow(id, bytes, len).unwrap();
    }
    void send_feature_report(uint8_t id, const std::vector<uint8_t>& bytes) {
        return send_feature_report_nothrow(id, bytes).unwrap();
    }
    size_t get_feature_report(uint8_t id, uint8_t* bytes, size_t cap) {
        return get_feature_report_nothrow(id, bytes, cap).unwrap();
    }
    std::vector<uint8_t> get_feature_report(uint8_t id, size_t cap) {
        return get_feature_report_nothrow(id, cap).unwrap();
    }
    ReportSize read_input_report(uint8_t* bytes, size_t cap, detail::Milliseconds timeout) {
        return read_input_report_nothrow(bytes, cap, timeout).unwrap();
    }
    InputReport read_input_report(size_t cap, detail::Milliseconds timeout) {
        return read_input_report_nothrow(cap, timeout).unwrap();
    }
    void clear_read_buffer() {
        return clear_read_buffer_nothrow().unwrap();
    }
    HidReportSubscription watch_input_reports(HidReportCallback cb) {
        return watch_input_reports_nothrow(std::move(cb)).unwrap();
    }
    void close() {
        return close_nothrow().unwrap();
    }
#endif
};
}
