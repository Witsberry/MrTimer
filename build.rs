fn main() {
    // Target triple, used by the updater to pick the right release asset.
    println!("cargo:rustc-env=MRTIMER_TARGET={}", std::env::var("TARGET").unwrap());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/brand/mrtimer.ico");

    // Explorer, taskbar and Start menu icon for mrtimer.exe.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/brand/mrtimer.ico");
        res.set("ProductName", "Mr.Timer");
        res.set("FileDescription", "Mr.Timer time tracker");
        res.set("CompanyName", "Witsberry Ltd");
        res.set("LegalCopyright", "© Witsberry Ltd");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows icon: {e}");
        }
    }
}
