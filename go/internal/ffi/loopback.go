package ffi

/*
#include "bridge.h"
struct loop {allblue_custom_sink_t *sink;};
static void bind_loop(void *ctx, allblue_custom_sink_t *sink) { ((struct loop *)ctx)->sink=sink; }
static size_t mtu(void *ctx) {return 182;}
static uint8_t ready(void *ctx){return 1;}
static allblue_status_t echo_packet(void *ctx,const uint8_t *p,size_t n,size_t *written){
    if(n>182) return ALLBLUE_ERR_PACKET_TOO_BIG;
    allblue_custom_sink_push_data(((struct loop *)ctx)->sink,p,n);
    *written=n; return ALLBLUE_OK;
}
static allblue_status_t close_loop(void *ctx){return ALLBLUE_OK;}
static void destroy_loop(void *ctx){allblue_custom_sink_free(((struct loop *)ctx)->sink);free(ctx);}
static allblue_status_t loop_open(struct loop *ctx,allblue_channel_t **out){
    allblue_custom_driver_vtable_t vt={sizeof(vt),ctx,bind_loop,mtu,ready,echo_packet,close_loop,destroy_loop};
    return allblue_open_custom(&vt,131072,ALLBLUE_WRITE_CHUNKED,out);
}
*/
import "C"

// Loopback opens the custom driver used by the SDK conformance tests.
// The returned injector is valid while the channel is open.
func Loopback() (*Channel, func([]byte), error) {
	driver := (*C.struct_loop)(C.calloc(1, C.sizeof_struct_loop))
	var p *C.allblue_channel_t
	if err := call(func() C.allblue_status_t { return C.loop_open(driver, &p) }); err != nil {
		return nil, nil, err
	}
	return &Channel{ptr: p}, func(b []byte) {
		C.allblue_custom_sink_push_flow_control(driver.sink, bytesPtr(b), C.size_t(len(b)))
	}, nil
}
