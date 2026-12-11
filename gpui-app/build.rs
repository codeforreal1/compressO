fn main() {
    println!("cargo::rustc-check-cfg=cfg(compresso_release)");
    let profile = std::env::var("PROFILE").unwrap_or_default();
    if profile == "release" {
        println!("cargo:rustc-cfg=compresso_release");
    }
    if let Ok(target) = std::env::var("TARGET") {
        println!("cargo:rustc-env=COMPRESSO_TARGET={target}");
    }
    println!("cargo:rerun-if-env-changed=PROFILE");
}
