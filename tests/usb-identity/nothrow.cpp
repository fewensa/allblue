#include <allblue/allblue.hpp>
#include <cassert>
#include <chrono>
using namespace allblue;
int main() {
    auto watcher = UsbHotplugWatcher::watch_nothrow();
    assert(watcher.ok());
    auto first = watcher.value().next_nothrow();
    assert(first.ok() && first.value()->kind == UsbHotplugKind::Attached);
    auto list = ALLBlue::devices_nothrow(Transport::Usb);
    assert(list.ok() && list.value().size() == 2);
    for (char receipt : {'A', 'B'}) {
        const auto marker = "&" + std::string(3, receipt) + "&";
        const auto &rows = list.value();
        const auto ep = rows[rows[0].id.find(marker) == std::string::npos].to_endpoint();
        auto ch = ALLBlue::open_nothrow(ep);
        assert(ch.ok() && ch.value().write_nothrow({0x53}).ok());
        auto reply = ch.value().read_exact_nothrow(1, std::chrono::seconds(2));
        assert(reply.ok() && reply.value()[0] == receipt);
        assert(ch.value().close_nothrow().ok());
        if (receipt == 'A') {
            auto stale = ALLBlue::open_nothrow(ep);
            assert(!stale.ok() && stale.error().status == Status::NotFound);
        }
    }
}
