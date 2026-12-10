fn main() {
    println!("cargo:rerun-if-env-changed=GHOSTTY_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_GHOSTTY").is_some() {
        let dir = std::env::var("GHOSTTY_LIB_DIR").expect("set GHOSTTY_LIB_DIR to the directory containing libghostty-vt.a");
        println!("cargo:rustc-link-search=native={dir}");
        println!("cargo:rustc-link-lib=static=ghostty-vt");
        let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        if target == "linux" {
            println!("cargo:rustc-link-lib=dylib=m");
        }
    }
}
