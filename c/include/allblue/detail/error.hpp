#pragma once

#include <allblue/allblue.h>
#include <chrono>
#include <cstdint>
#include <functional>
#include <limits>
#include <memory>
#include <mutex>
#include <optional>
#include <stdexcept>
#include <string>
#include <unordered_map>
#include <utility>
#include <variant>
#include <vector>

#if defined(__cpp_exceptions) || defined(__EXCEPTIONS) || defined(_CPPUNWIND)
#define ALLBLUE_HAS_EXCEPTIONS 1
#endif

namespace allblue {
enum class Status : int32_t {
    Ok = ALLBLUE_OK, InvalidArg = ALLBLUE_ERR_INVALID_ARG, NotFound = ALLBLUE_ERR_NOT_FOUND,
    Permission = ALLBLUE_ERR_PERMISSION, Timeout = ALLBLUE_ERR_TIMEOUT,
    Disconnected = ALLBLUE_ERR_DISCONNECTED, PacketTooBig = ALLBLUE_ERR_PACKET_TOO_BIG,
    Unsupported = ALLBLUE_ERR_UNSUPPORTED, Busy = ALLBLUE_ERR_BUSY, Io = ALLBLUE_ERR_IO,
    Internal = ALLBLUE_ERR_INTERNAL, Cancelled = ALLBLUE_ERR_CANCELLED
};

struct Error {
    Status status;
    int os_error; // ABI v1 exposes a diagnostic string, with no separate OS code.
    std::string message;
};

#ifdef ALLBLUE_HAS_EXCEPTIONS
class Exception : public std::runtime_error {
public:
    explicit Exception(Error error) : std::runtime_error(error.message), error_(std::move(error)) {}
    const Error& error() const noexcept { return error_; }
private:
    Error error_;
};
#endif

template<class T>
class Result {
public:
    Result(T value) : data_(std::move(value)) {}
    Result(Error error) : data_(std::move(error)) {}
    bool ok() const noexcept { return data_.index() == 0; }
    T& value() & { return std::get<0>(data_); }
    const T& value() const & { return std::get<0>(data_); }
    T&& value() && { return std::get<0>(std::move(data_)); }
    const Error& error() const { return std::get<1>(data_); }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    T unwrap() && {
        if (!ok()) throw Exception(std::get<1>(std::move(data_)));
        return std::move(*this).value();
    }
#endif
private:
    std::variant<T, Error> data_;
};

template<>
class Result<void> {
public:
    Result() = default;
    Result(Error error) : error_(std::move(error)) {}
    static Result success() { return {}; }
    bool ok() const noexcept { return !error_; }
    const Error& error() const { return *error_; }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    void unwrap() && { if (error_) throw Exception(std::move(*error_)); }
#endif
private:
    std::optional<Error> error_;
};

namespace detail {
template<class F>
auto attempt(F&& f) noexcept -> decltype(f()) {
#ifdef ALLBLUE_HAS_EXCEPTIONS
    try { return f(); }
    catch (...) { return Error{Status::Internal, 0, {}}; }
#else
    return f();
#endif
}

inline Error failure(int32_t code, const char* diagnostic) noexcept {
#ifdef ALLBLUE_HAS_EXCEPTIONS
    try {
#endif
        return {static_cast<Status>(code), 0, diagnostic ? diagnostic : ""};
#ifdef ALLBLUE_HAS_EXCEPTIONS
    } catch (...) { return {static_cast<Status>(code), 0, {}}; }
#endif
}

inline Result<void> checked(allblue_status_t status) noexcept {
    if (status != ALLBLUE_OK) return failure(status, allblue_last_error_message());
    return {};
}

using Milliseconds = std::chrono::milliseconds;
inline bool valid_timeout(Milliseconds timeout) {
    return timeout.count() >= 0 && timeout.count() <= UINT32_MAX;
}

inline std::optional<std::string> optional_string(const char* s) {
    return s ? std::optional<std::string>(s) : std::nullopt;
}

template<class F>
Result<std::vector<uint8_t>> read_bytes(size_t cap, F read) noexcept {
    return attempt([&]() -> Result<std::vector<uint8_t>> {
        std::vector<uint8_t> bytes(cap);
        auto count = read(bytes.data(), cap);
        if (!count.ok()) return count.error();
        bytes.resize(count.value());
        return bytes;
    });
}

// A native callback may unregister itself while another invocation is entering.
// Use an opaque ID so even that late invocation never dereferences retired storage.
template<class T>
class CallbackPin {
    struct Registry {
        std::mutex mutex;
        uintptr_t last = 0;
        std::unordered_map<uintptr_t, std::shared_ptr<T>> entries;
    };
    static Registry& registry() {
        // Global subscriptions can be cancelled by destructors in other translation units.
        static Registry* const instance = new Registry;
        return *instance;
    }
    uintptr_t id_;
public:
    explicit CallbackPin(T callback) {
        auto value = std::make_shared<T>(std::move(callback));
        auto& r = registry();
        std::lock_guard<std::mutex> lock(r.mutex);
        do { id_ = ++r.last; } while (!id_ || r.entries.count(id_));
        r.entries.emplace(id_, std::move(value));
    }
    CallbackPin(const CallbackPin&) = delete;
    CallbackPin& operator=(const CallbackPin&) = delete;
    ~CallbackPin() {
        auto& r = registry();
        // Destroy user captures outside the registry lock (destructors may reenter).
        std::shared_ptr<T> retired;
        std::lock_guard<std::mutex> lock(r.mutex);
        retired = std::move(r.entries.at(id_));
        r.entries.erase(id_);
    }
    void* context() const { return reinterpret_cast<void*>(id_); }
    static std::shared_ptr<T> acquire(void* context) {
        auto& r = registry();
        std::lock_guard<std::mutex> lock(r.mutex);
        auto it = r.entries.find(reinterpret_cast<uintptr_t>(context));
        return it == r.entries.end() ? nullptr : it->second;
    }
};

template<class T, class F>
inline void callback(void* context, F call) noexcept {
#ifdef ALLBLUE_HAS_EXCEPTIONS
    try {
#endif
        if (auto pin = CallbackPin<T>::acquire(context)) call(*pin);
#ifdef ALLBLUE_HAS_EXCEPTIONS
    } catch (...) { /* Foreign stacks cannot propagate user exceptions. */ }
#endif
}

// The cleanup closure owns the callback pin through native unregistration.
template<class Tag>
class Subscription {
    struct Cleanup {
        std::function<void()> stop;
        ~Cleanup() { if (stop) stop(); }
    };
    std::unique_ptr<Cleanup> cleanup_;
public:
    Subscription() = default;
    explicit Subscription(std::function<void()> stop)
        : cleanup_(new Cleanup{std::move(stop)}) {}
    void cancel() noexcept { cleanup_.reset(); }
};

template<class Item, class Raw, Item (*Convert)(const Raw&)>
struct DiscoveryCallbacks {
    std::function<bool(const Item&)> filter;
    std::function<void(const Item&)> notify;
    static uint8_t accept(const Raw* raw, void* ctx) noexcept {
        uint8_t accepted = 0;
        callback<DiscoveryCallbacks>(ctx, [&](auto& f) { accepted = f.filter(Convert(*raw)); });
        return accepted;
    }
    static void arrived(const Raw* raw, void* ctx) noexcept {
        callback<DiscoveryCallbacks>(ctx, [&](auto& f) { f.notify(Convert(*raw)); });
    }
};

template<class Sub, class Raw, class Callbacks, class Start, class Stop>
Result<Sub> discover(Callbacks callbacks, Start start, Stop stop, const char* (*diagnostic)()) noexcept {
    if (!callbacks.notify) return failure(ALLBLUE_ERR_INVALID_ARG, "Missing discovery callback");
    return attempt([&]() -> Result<Sub> {
        auto filter = callbacks.filter ? Callbacks::accept : nullptr;
        auto pin = std::make_shared<CallbackPin<Callbacks>>(std::move(callbacks));
        auto ptr = std::make_shared<Raw*>(nullptr);
        Sub sub([=] { if (*ptr) stop(*ptr); (void)pin; });
        auto status = start(filter, Callbacks::arrived, pin->context(), ptr.get());
        if (status != 0) return failure(status, diagnostic());
        return sub;
    });
}

template<class Item, class Raw, class Convert, class Release>
Result<std::vector<Item>> snapshot(Raw* list, size_t count, Convert convert, Release release) noexcept {
    auto free_list = [=](Raw* ptr) { release(ptr, count); };
    std::unique_ptr<Raw, decltype(free_list)> guard(list, free_list);
    return attempt([&]() -> Result<std::vector<Item>> {
        std::vector<Item> devices;
        devices.reserve(count);
        for (size_t i = 0; i < count; ++i) devices.push_back(convert(list[i]));
        return devices;
    });
}
} // namespace detail
} // namespace allblue
