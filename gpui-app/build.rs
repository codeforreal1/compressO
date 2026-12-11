fn main() {
    println!("cargo::rustc-check-cfg=cfg(compresso_release)");
    let profile = std::env::var("PROFILE").unwrap_or_default();
    if profile == "release" {
        println!("cargo:rustc-cfg=compresso_release");
    }
    println!("cargo:rerun-if-env-changed=PROFILE");
}
