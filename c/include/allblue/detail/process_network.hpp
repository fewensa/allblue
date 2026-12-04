#pragma once

#include "net_endpoint.hpp"

namespace allblue {
class ProcessNetworkBinding {
    struct Release {
        void operator()(allblue_process_network_lease_t* lease) const noexcept {
            allblue_process_network_release(lease);
        }
    };
    std::unique_ptr<allblue_process_network_lease_t, Release> lease_;
    explicit ProcessNetworkBinding(allblue_process_network_lease_t* lease) : lease_(lease) {}
public:
    static Result<ProcessNetworkBinding> acquire_nothrow(const NetworkBinding& selected) noexcept {
        auto binding = selected.native();
        allblue_process_network_lease_t* lease = nullptr;
        auto status = allblue_process_network_acquire(&binding, &lease);
        if (status != ALLBLUE_OK) return detail::failure(status, allblue_last_error_message());
        return ProcessNetworkBinding(lease);
    }
    Result<void> close_nothrow() noexcept {
        auto result = detail::checked(allblue_process_network_release(lease_.get()));
        if (result.ok()) lease_.release();
        return result;
    }
#ifdef ALLBLUE_HAS_EXCEPTIONS
    static ProcessNetworkBinding acquire(const NetworkBinding& selected) {
        return acquire_nothrow(selected).unwrap();
    }
    void close() { close_nothrow().unwrap(); }
#endif
};
}
