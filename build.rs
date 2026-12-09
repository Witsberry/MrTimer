fn main() {
    // Target triple, used by the updater to pick the right release asset.
    println!("cargo:rustc-env=MRTIMER_TARGET={}", std::env::var("TARGET").unwrap());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/brand/mrtimer.ico");

    // The built-in Google client for one-click Drive connect. CI passes it
    // as environment variables (repository secrets). Local builds read the
    // same two lines from google-client.env, which git ignores:
    //   MRTIMER_GOOGLE_CLIENT_ID=...
    //   MRTIMER_GOOGLE_CLIENT_SECRET=...
    println!("cargo:rerun-if-changed=google-client.env");
    let file = std::fs::read_to_string("google-client.env").unwrap_or_default();
    for key in ["MRTIMER_GOOGLE_CLIENT_ID", "MRTIMER_GOOGLE_CLIENT_SECRET"] {
        println!("cargo:rerun-if-env-changed={key}");
        if std::env::var(key).is_ok_and(|v| !v.trim().is_empty()) {
            continue; // option_env! sees the real variable.
        }
        let value = file.lines().filter_map(|l| l.trim().split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches('"'));
        if let Some(v) = value.filter(|v| !v.is_empty() && !v.contains(char::is_whitespace)) {
            println!("cargo:rustc-env={key}={v}");
        }
    }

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
