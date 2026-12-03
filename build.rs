fn main() {
    cc::Build::new()
        .include("third_party/libpo/include")
        .include("third_party/libpo/src")
        .file("third_party/libpo/src/po33.c")
        .file("third_party/libpo/src/po33_data.c")
        .file("third_party/libpo/src/po_stereo.c")
        .file("third_party/knock_po33.c")
        .warnings(false)
        .compile("knock_po33");
    println!("cargo:rerun-if-changed=third_party/knock_po33.c");
    println!("cargo:rerun-if-changed=third_party/libpo/src/po33.c");
    println!("cargo:rerun-if-changed=third_party/libpo/src/po_stereo.c");
}
