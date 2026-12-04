#pragma once
#include "discovery.hpp"

namespace allblue {
enum class UsbHotplugKind { Attached = 1, PermissionGranted = 2, Detached = 3 };
struct UsbHotplugEvent { UsbHotplugKind kind; ALLBlueDevice device; };
class UsbHotplugWatcher {
    std::unique_ptr<allblue_usb_hotplug_t, decltype(&allblue_usb_hotplug_close)> handle_;
    explicit UsbHotplugWatcher(allblue_usb_hotplug_t* h) : handle_(h, allblue_usb_hotplug_close) {}
public:
    static Result<UsbHotplugWatcher> watch_nothrow() noexcept {
        allblue_usb_hotplug_t* h = nullptr;
        auto status = detail::checked(allblue_usb_watch_hotplug(&h));
        if (!status.ok()) return status.error();
        return UsbHotplugWatcher(h);
    }
    Result<std::optional<UsbHotplugEvent>> next_nothrow(uint32_t timeout_ms = 0) noexcept {
        return detail::attempt([&]() -> Result<std::optional<UsbHotplugEvent>> {
            allblue_device_t* row = nullptr;
            int32_t kind;
            auto status = detail::checked(allblue_usb_hotplug_next(handle_.get(), timeout_ms, &kind, &row));
            if (!status.ok()) return status.error();
            if (!row) return std::optional<UsbHotplugEvent>{};
            auto release = [](allblue_device_t* p) { allblue_devices_free(p, 1); };
            std::unique_ptr<allblue_device_t, decltype(release)> owner(row, release);
            return std::optional<UsbHotplugEvent>{{static_cast<UsbHotplugKind>(kind), detail::device_from_native(*row)}};
        });
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    static UsbHotplugWatcher watch() { return watch_nothrow().unwrap(); }
    std::optional<UsbHotplugEvent> next(uint32_t timeout_ms = 0) { return next_nothrow(timeout_ms).unwrap(); }
#endif
};
} // namespace allblue
