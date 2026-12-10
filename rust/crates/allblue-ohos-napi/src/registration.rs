#[used]
#[link_section = ".init_array"]
static REGISTER: unsafe extern "C" fn() = allblue_ohos_napi_register_module;

extern "C" {
    fn allblue_ohos_napi_register_module();
}
