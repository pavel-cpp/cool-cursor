fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // The icon generator is built by this same script, before the icon exists.
    if std::path::Path::new("assets/icon.ico").exists() {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Cursor Trail")
            .set("FileDescription", "Cursor Trail")
            .compile()
            .expect("failed to embed resources");
    }
}
