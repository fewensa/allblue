#include <allblue/allblue.hpp>
#include <chrono>
#include <cstdlib>

int main() {
    using namespace allblue;
    using namespace std::chrono_literals;
    TcpEndpoint endpoint("127.0.0.1", static_cast<uint16_t>(std::atoi(std::getenv("TCP_PORT"))));
    const uint8_t request = 0x41;
    uint8_t response = 0;
#ifdef ALLBLUE_HAS_EXCEPTIONS
    auto channel = ALLBlue::open(endpoint);
    channel.write(&request, 1);
    channel.read_exact(&response, 1, 5s);
    channel.close();
#else
    auto result = ALLBlue::open_nothrow(endpoint);
    if (!result.ok()) return 1;
    auto channel = std::move(result).value();
    if (!channel.write_nothrow(&request, 1).ok() ||
        !channel.read_exact_nothrow(&response, 1, 5s).ok() ||
        !channel.close_nothrow().ok()) return 1;
#endif
    return response == 0x42 ? 0 : 1;
}
