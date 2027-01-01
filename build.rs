fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    winresource::WindowsResource::new()
        .set_icon("icon.ico")
        .set("ProductName", "P's Shutdown Timer")
        .set("FileDescription", "P's Shutdown Timer")
        .compile()
        .expect("failed to embed icon and version info");
}
