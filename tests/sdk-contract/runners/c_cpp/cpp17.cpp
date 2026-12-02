#include "sdk.h"
#include <allblue/allblue.hpp>
#include <allblue/allblue_hid.hpp>

using namespace allblue;
using namespace std::chrono;
int sdk_net_transport(void) { return static_cast<int>(Transport::Net); }
struct Sdk {
    Channel ch;
    hid::ALLBlueHidDevice hid;
    WatchSubscription watch[8], state;
    hid::HidReportSubscription reports;
};
static thread_local std::string diagnostic;
static int failed(const Error &e) {
    diagnostic = e.message;
    return static_cast<int>(e.status);
}
// Both paths use the public wrapper. Copy the error while its owner is alive.
#ifdef ALLBLUE_HAS_EXCEPTIONS
#define TAKE(dest, method, ...)                                                                              \
    try {                                                                                                    \
        dest method(__VA_ARGS__);                                                                            \
        return 0;                                                                                            \
    } catch (const Exception &e) {                                                                           \
        return failed(e.error());                                                                            \
    }
#define CALL(method, ...) TAKE(, method, __VA_ARGS__)
#else
#define TAKE(dest, method, ...)                                                                              \
    {                                                                                                        \
        auto result = method##_nothrow(__VA_ARGS__);                                                         \
        if (!result.ok()) {                                                                                  \
            return failed(result.error());                                                                   \
        }                                                                                                    \
        dest std::move(result).value();                                                                      \
        return 0;                                                                                            \
    }
#define CALL(method, ...)                                                                                    \
    {                                                                                                        \
        auto result = method##_nothrow(__VA_ARGS__);                                                         \
        return result.ok() ? 0 : failed(result.error());                                                     \
    }
#endif

Sdk *sdk_new() { return new Sdk; }
void sdk_free(Sdk *s) { delete s; }
int sdk_open(Sdk *s, Peer *p, int cap, int mode) {
    CustomEndpoint ep(contract_table(p), cap, static_cast<WriteMode>(mode));
    TAKE(s->ch =, ALLBlue::open, ep)
}
int sdk_hid_open(Sdk *s, Peer *p, int features) {
    TAKE(s->hid =, hid::ALLBlueHidDevice::open_custom, contract_hid_table(p, features))
}
int sdk_read(Sdk *s, uint8_t *b, size_t n, int ms, size_t *len) {
    TAKE(*len =, s->ch.read, b, n, milliseconds(ms))
}
int sdk_exact(Sdk *s, uint8_t *b, size_t n, int ms) { CALL(s->ch.read_exact, b, n, milliseconds(ms)) }
int sdk_poll(Sdk *s, uint8_t *b, size_t n, size_t *len) { TAKE(*len =, s->ch.try_read, b, n) }
int sdk_write(Sdk *s, const uint8_t *b, size_t n) { CALL(s->ch.write, b, n) }
const char *sdk_message(Sdk *) { return diagnostic.c_str(); }
int sdk_clear(Sdk *s) { CALL(s->ch.clear_read_buffer) }
int sdk_close(Sdk *s) { CALL(s->ch.close) }
int sdk_flow(Sdk *s, int credits, int mtu) {
    if (credits < 0) {
        CALL(s->ch.set_custom_flow, nullptr)
    }
    CustomFlowConfig config(credits, mtu, [](auto b, size_t n) {
        return FlowDecision{n ? b[0] : 0, n >= 3 ? std::optional<uint32_t>(b[1] | b[2] << 8) : std::nullopt};
    });
    CALL(s->ch.set_custom_flow, std::move(config))
}
int sdk_watch(Sdk *s, int slot, Receive cb, void *ctx) {
    TAKE(s->watch[slot] =, s->ch.watch, [=](auto b, size_t n) { cb(b, n, ctx); })
}
int sdk_unwatch(Sdk *s, int slot) {
    s->watch[slot].cancel();
    return 0;
}
int sdk_state_watch(Sdk *s, allblue_watch_state_fn cb, void *ctx) {
    TAKE(s->state =, s->ch.watch_state, [=](auto state) { cb(static_cast<int>(state), ctx); })
}
int sdk_output(Sdk *s, uint8_t id, const uint8_t *b, size_t n, size_t *len) {
    TAKE(*len =, s->hid.write_output_report, id, b, n)
}
int sdk_send(Sdk *s, uint8_t id, const uint8_t *b, size_t n) { CALL(s->hid.send_feature_report, id, b, n) }
int sdk_feature(Sdk *s, uint8_t id, uint8_t *b, size_t n, size_t *len) {
    TAKE(*len =, s->hid.get_feature_report, id, b, n)
}
int sdk_input(Sdk *s, uint8_t *id, uint8_t *b, size_t n, int ms, size_t *len) {
    auto receive = [&](hid::ReportSize report) {
        *id = report.first;
        *len = report.second;
    };
#ifdef ALLBLUE_HAS_EXCEPTIONS
    try {
        receive(s->hid.read_input_report(b, n, milliseconds(ms)));
        return 0;
    } catch (const Exception &e) {
        return failed(e.error());
    }
#else
    auto result = s->hid.read_input_report_nothrow(b, n, milliseconds(ms));
    if (!result.ok())
        return failed(result.error());
    receive(result.value());
    return 0;
#endif
}
int sdk_hid_watch(Sdk *s, allblue_hid_watch_report_fn cb, void *ctx) {
    TAKE(s->reports =, s->hid.watch_input_reports, [=](auto id, auto b, size_t n) { cb(id, b, n, ctx); })
}
int sdk_hid_clear(Sdk *s) { CALL(s->hid.clear_read_buffer) }
int sdk_hid_close(Sdk *s) { CALL(s->hid.close) }
