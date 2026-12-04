#include <allblue/allblue.hpp>
#include <cassert>
#include <cerrno>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <unistd.h>
#include <utility>

using namespace allblue;

template<class T>
static T checked(Result<T> result) {
    assert(result.ok());
    return std::move(result).value();
}

static AccessResult access(const Endpoint& ep, bool interactive) {
    auto request = AccessRequest::open(ep);
#ifdef ALLBLUE_HAS_EXCEPTIONS
    return interactive ? ALLBlue::request_access(request) : ALLBlue::access_status(request);
#else
    return checked(interactive ? ALLBlue::request_access_nothrow(request) : ALLBlue::access_status_nothrow(request));
#endif
}

template<class Target>
static void receipt(const Target& ep, bool interactive, uint8_t expected) {
    OpenOptions options;
    options.interactive = interactive;
#ifdef ALLBLUE_HAS_EXCEPTIONS
    auto ch = ALLBlue::open(ep, options);
    ch.write({0x53});
    assert(ch.read_exact(1, std::chrono::seconds(2)).at(0) == expected);
    ch.close();
#else
    auto ch = checked(ALLBlue::open_nothrow(ep, options));
    assert(ch.write_nothrow({0x53}).ok());
    assert(checked(ch.read_exact_nothrow(1, std::chrono::seconds(2))).at(0) == expected);
    assert(ch.close_nothrow().ok());
#endif
}

static void native_fd() {
    int fd = open("/dev/null", O_RDONLY);
    assert(fd >= 0);
    int owned = -1;
    {
        auto prepared = access(UsbEndpoint(0x1209, 1).android_fd(fd).device_id("borrowed-fd"), true).endpoint();
        auto target = prepared.native();
        assert(target && target->kind == ALLBLUE_TRANSPORT_USB);
        auto usb = static_cast<const allblue_usb_open_opts_t*>(target->options);
        owned = usb->android_fd;
        assert(owned >= 0 && owned != fd && !std::strcmp(usb->device_id, "borrowed-fd"));
        assert(close(fd) == 0);
        auto failed = ALLBlue::open_nothrow(prepared);
        assert(!failed.ok() && failed.error().status == Status::InvalidArg);
        assert(fcntl(owned, F_GETFD) >= 0);
    }
    assert(fcntl(owned, F_GETFD) == -1 && errno == EBADF);
}

int main(int argc, char** argv) {
    if (argc == 2 && !std::strcmp(argv[1], "--native-fd")) {
        native_fd();
        return 0;
    }
    auto rows = checked(ALLBlue::devices_nothrow(Transport::Usb));
    assert(rows.size() == 2);
    for (const auto& row : rows) {
        auto ep = row.to_endpoint();
        auto passive = access(ep, false);
        assert(passive.status == AccessStatus::PermissionNeeded && !passive.endpoint());
        auto refused = ALLBlue::open_nothrow(ep, OpenOptions{});
        assert(!refused.ok() && refused.error().status == Status::Permission);
        if (const char* reply = std::getenv("USB_FIXTURE_REPLY")) {
            auto result = access(ep, true);
            auto expected = !std::strcmp(reply, "denied") ? AccessStatus::Denied : AccessStatus::Timeout;
            assert(result.status == expected && !result.endpoint());
        } else if (row.id == "attachment-a") {
            auto grant = access(ep, true);
            assert(grant.status == AccessStatus::Ready && grant.endpoint());
            receipt(grant.endpoint(), false, 'A');
            assert(access(ep, false).status == AccessStatus::Unavailable);
        } else {
            assert(row.id == "attachment-b");
            receipt(ep, true, 'B');
            assert(access(ep, false).status == AccessStatus::Ready);
            receipt(ep, false, 'B');
        }
    }
}
