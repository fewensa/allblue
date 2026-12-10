fn main() {
    println!("cargo:rerun-if-changed=ohos");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("ohos") {
        return;
    }
    let mut build = cc::Build::new();
    build
        .include("ohos")
        .file("ohos/packet_port.c")
        .file("ohos/net_port.c");
    for name in [
        "post_packet",
        "post_submitted",
        "post_net",
        "complete_net",
        "post_classic",
        "complete_classic",
    ] {
        build.define(
            &format!("allblue_dart_{name}"),
            format!("allblue_dart_impl_{name}").as_str(),
        );
    }
    build.compile("allblue_dart_ports");
}
