//! Gives the macOS binary an identity: an Info.plist linked into the
//! executable's `__TEXT,__info_plist` section, which macOS reads as the main
//! bundle's even without an .app around it. Wacom's touch library looks up
//! the frontmost app's bundle identifier and crashes on one without.

fn main() {
    println!("cargo:rerun-if-changed=Info.plist");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let plist = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("Info.plist");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display());
    }
}
