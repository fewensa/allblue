#include <allblue/allblue.hpp>
#include <cassert>
#include <chrono>
#include <string>

using namespace allblue;
int main() {
    auto devices = ALLBlue::devices(Transport::Usb);
    assert(devices.size() == 2);
    auto a = devices.at(devices[0].id.find("&AAA&") == std::string::npos).to_endpoint();
    auto b = devices.at(devices[0].id.find("&BBB&") == std::string::npos).to_endpoint();
    auto probe = [](const Endpoint &endpoint, uint8_t expected) {
        auto channel = ALLBlue::open(endpoint);
        channel.write({0x53});
        assert(channel.read_exact(1, std::chrono::seconds(2)).at(0) == expected);
        channel.close();
    };
    probe(a, 'A');
    auto stale = ALLBlue::open_nothrow(a);
    assert(!stale.ok() && stale.error().status == Status::NotFound);
    probe(b, 'B');
}
