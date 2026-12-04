#include <allblue/allblue.hpp>
#ifdef ALLBLUE_ENABLE_HID
#include <allblue/allblue_hid.hpp>
#endif
#include <iostream>

using namespace allblue;
using namespace std::chrono_literals;

// With no arguments, list channels and HID devices. To write, pass a channel ID,
// a text payload and optionally single, chunked, ivt or custom (credit byte).
static WriteMode mode_for(const std::string& name) {
    if (name == "single") return WriteMode::SinglePacket;
    if (name == "chunked") return WriteMode::Chunked;
    if (name == "ivt") return WriteMode::IvtFf03;
    if (name == "custom") return WriteMode::CustomFlow;
    throw std::invalid_argument("Unknown write mode");
}

int main(int argc, char** argv) try {
    if (argc != 1 && argc != 3 && argc != 4) return 2;
    bool found = false;
    for (const auto& device : ALLBlue::devices()) {
        std::cout << device.id << '\n';
        if (argc < 3 || device.id != argv[1]) continue;
        found = true;
        auto mode = argc == 4 ? mode_for(argv[3]) : WriteMode::Default;
        auto ep = device.to_endpoint();
        if (mode == WriteMode::IvtFf03) {
            if (auto* ble = std::get_if<BleEndpoint>(&ep)) ble->profile(BleProfile::IvtFf00);
        }
        auto prepared = ALLBlue::request_access(AccessRequest::open(ep));
        if (prepared.status != AccessStatus::Ready && prepared.status != AccessStatus::RequiresOperation) {
            std::cerr << "Access status " << static_cast<int>(prepared.status) << '\n';
            return 1;
        }
        OpenOptions options;
        options.interactive = prepared.status == AccessStatus::RequiresOperation;
        auto ch = options.interactive ? ALLBlue::open(ep, options) : ALLBlue::open(prepared.endpoint(), options);
        if (mode == WriteMode::CustomFlow) {
            ch.set_custom_flow({4, 16, [](const uint8_t* p, size_t n) {
                return FlowDecision{n ? p[0] : 0, std::nullopt};
            }});
        }
        auto watch = ch.watch([](const uint8_t*, size_t n) { std::cout << "Received " << n << " bytes\n"; });
        std::string payload(argv[2]);
        ch.write(reinterpret_cast<const uint8_t*>(payload.data()), payload.size(), mode);
        // Watchers receive a separate copy. A reader can still consume the response.
        auto reply = ch.read(64, 2s);
        std::cout << "Read " << reply.size() << " bytes\n";
    }
#ifdef ALLBLUE_ENABLE_HID
    for (const auto& device : hid::ALLBlueHidDevice::devices()) std::cout << "HID " << device.id << '\n';
#endif
    return argc == 1 || found ? 0 : 1;
} catch (const std::exception& e) {
    std::cerr << e.what() << '\n';
    return 1;
}
