fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=windows");
    // Does nothing when the target is not Windows.
    embed_resource::compile(
        "windows/packet.rc",
        embed_resource::ParamsIncludeDirs(["windows"]),
    )
    .manifest_required()
    .unwrap();
}
