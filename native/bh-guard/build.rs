fn main() {
    println!("cargo:rerun-if-env-changed=BH_CORE_LIB_DIR");
    if let Ok(dir) = std::env::var("BH_CORE_LIB_DIR") {
        println!("cargo:rustc-link-search=native={dir}");
        println!("cargo:rustc-link-lib=static=bh_core_obf");
    }
}
