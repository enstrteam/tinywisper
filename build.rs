fn main() {
    println!("cargo:rerun-if-changed=assets/AppIcon.ico");

    #[cfg(target_os = "windows")]
    if std::env::var_os("CARGO_CFG_TARGET_OS").as_deref() == Some(std::ffi::OsStr::new("windows")) {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/AppIcon.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource failed: {e}");
        }
    }
}
