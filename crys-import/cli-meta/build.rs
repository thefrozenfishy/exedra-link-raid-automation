//! Embed the app icon (the old PyInstaller exe used the same icon.ico).
fn main() {
    println!("cargo:rerun-if-changed=../../icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::path::Path::new("../../icon.ico").exists() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../icon.ico");
        if let Err(e) = res.compile() {
            // Missing Windows SDK resource compiler: still build, just without the icon.
            println!("cargo:warning=could not embed icon.ico: {e}");
        }
    }
}
