#pragma once

#include "error.hpp"

namespace allblue {
enum class WriteMode : int32_t {
    Default = ALLBLUE_WRITE_DEFAULT, SinglePacket = ALLBLUE_WRITE_SINGLE_PACKET,
    Chunked = ALLBLUE_WRITE_CHUNKED, IvtFf03 = ALLBLUE_WRITE_IVT_FF03,
    CustomFlow = ALLBLUE_WRITE_CUSTOM_FLOW
};
enum class WriteOutcome { Success, Failure, Cancelled };
enum class WriteConfirmation { DriverAccepted, OsAccepted, PeerAcknowledged };
struct WriteReport {
    WriteOutcome outcome;
    WriteConfirmation confirmation;
    size_t confirmed_bytes;
    std::optional<size_t> submitted_unknown_bytes;
    size_t unsubmitted_bytes;
    bool observes_submission;
    std::optional<Error> error;
};
using SubmittedCallback = std::function<void()>;
struct FlowDecision {
    int32_t credit_delta = 0;
    std::optional<uint32_t> new_mtu;
};
using FlowParser = std::function<FlowDecision(const uint8_t*, size_t)>;
struct CustomFlowConfig {
    uint32_t initial_credits, initial_mtu;
    FlowParser parse;
    CustomFlowConfig(uint32_t credits, uint32_t mtu, FlowParser parser)
        : initial_credits(credits), initial_mtu(mtu), parse(std::move(parser)) {}
};

namespace detail {
struct FlowBox {
    CallbackPin<FlowParser> parser;
    allblue_custom_flow_t native;
    explicit FlowBox(CustomFlowConfig config)
        : parser(std::move(config.parse)),
          native{sizeof(native), config.initial_credits, config.initial_mtu, parse, parser.context()} {}
    static void parse(const uint8_t* bytes, size_t len, int32_t* credits, int32_t* mtu, void* ctx) noexcept {
        *credits = 0;
        *mtu = 0;
        callback<FlowParser>(ctx, [&](auto& fn) {
            const auto decision = fn(bytes, len);
            *credits = decision.credit_delta;
            if (decision.new_mtu && *decision.new_mtu <= INT32_MAX)
                *mtu = static_cast<int32_t>(*decision.new_mtu);
        });
    }
};
}
}
