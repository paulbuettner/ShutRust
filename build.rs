fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    winresource::WindowsResource::new()
        .set_icon("icon.ico")
        .set("ProductName", "ShutRust")
        .set("FileDescription", "ShutRust")
        .compile()
        .expect("failed to embed icon and version info");
}
