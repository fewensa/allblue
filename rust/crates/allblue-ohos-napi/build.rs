fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("ohos") {
        build_ohos();
    }
}

fn build_ohos() {
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-changed=../../../c/include/allblue");
    println!("cargo:rerun-if-env-changed=ALLBLUE_OHOS_LIB_DIR");
    if let Some(path) = std::env::var_os("ALLBLUE_OHOS_LIB_DIR") {
        println!("cargo:rustc-link-search=native={}", path.to_string_lossy());
    }
    cc::Build::new()
        .files([
            "native/module.c",
            "native/host.c",
            "native/sdk.c",
            "native/watch.c",
            "native/flow.c",
            "native/endpoint.c",
            "native/value.c",
            "native/registry.c",
            "native/loopback.c",
            "native/net.c",
            "native/submission.c",
            "native/blocking.c",
        ])
        .include("../../../c/include")
        .define("_POSIX_C_SOURCE", "200809L")
        .flag_if_supported("-std=c11")
        .warnings(true)
        .compile("allblue_ohos_napi_c");
    // The core can still hold the registered dispatch pointer after an
    // ArkTS environment shuts down. Its address stays valid for the process.
    println!("cargo:rustc-link-arg-cdylib=-Wl,-z,nodelete");
    for library in ["allblue", "allblue_hid", "ace_napi.z", "dl"] {
        println!("cargo:rustc-link-lib=dylib={library}");
    }
}
