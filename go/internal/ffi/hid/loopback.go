package hid

/*
#include "bridge.h"
#include <string.h>
struct loop {allblue_hid_input_sink_t *sink; uint8_t feature[64]; size_t len;uint8_t id;};
static void bind_loop(void *ctx,allblue_hid_input_sink_t *sink){((struct loop *)ctx)->sink=sink;}
static int32_t echo(void *ctx,uint8_t id,const uint8_t *p,size_t n,size_t *written){
    int32_t rc=allblue_hid_input_sink_push(((struct loop *)ctx)->sink,id,p,n);
    if (!rc) *written=n;
    return rc;
}
static int32_t send_feature(void *ctx,uint8_t id,const uint8_t *p,size_t n){
    struct loop *d=ctx;
    if(n>sizeof(d->feature)) return ALLBLUE_HID_ERR_PACKET_TOO_BIG;
    if(n) memcpy(d->feature,p,n);
    d->len=n;d->id=id;return 0;
}
static int32_t get_feature(void *ctx,uint8_t id,uint8_t *p,size_t n,size_t *got){
    struct loop *d=ctx;
    if (id!=d->id) return ALLBLUE_HID_ERR_NOT_FOUND;
    if (n<d->len) return ALLBLUE_HID_ERR_PACKET_TOO_BIG;
    if(d->len) memcpy(p,d->feature,d->len);
    *got=d->len;return 0;
}
static void destroy_loop(void *ctx){allblue_hid_input_sink_free(((struct loop*)ctx)->sink);free(ctx);}
static int32_t open_loop(allblue_hid_device_t **out) {
    struct loop *ctx=calloc(1,sizeof(*ctx));if(!ctx)return ALLBLUE_HID_ERR_INTERNAL;
    allblue_hid_custom_vtable_t vt={sizeof(vt),ctx,bind_loop,echo,send_feature,get_feature,destroy_loop};
    return allblue_hid_open_custom(&vt,out);
}
*/
import "C"

// Loopback opens the report driver used by the SDK conformance tests.
func Loopback() (*Device, error) {
	var p *C.allblue_hid_device_t
	if err := call(func() C.int32_t { return C.open_loop(&p) }); err != nil {
		return nil, err
	}
	return &Device{p}, nil
}
