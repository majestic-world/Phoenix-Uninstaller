fn main() {
    println!("cargo:rerun-if-changed=assets/phoenix.rc");
    println!("cargo:rerun-if-changed=assets/fenix-dourada.ico");
    embed_resource::compile_for(
        "assets/phoenix.rc",
        &["phoenix-uninstaller"],
        embed_resource::NONE,
    )
    .manifest_required()
    .expect("failed to embed the application icon");
}
