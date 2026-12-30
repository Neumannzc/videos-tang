use std::path::PathBuf;
fn main() {
    pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("libcurl")
        .expect("install libcurl4-openssl-dev");
    let mut shim = cc::Build::new();
    for lib in ["libsecret-1", "pangocairo"] {
        let info = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(lib)
            .unwrap();
        shim.includes(info.include_paths);
    }
    for name in ["vault", "text", "effects", "inference"] {
        let src = format!("native/{name}.c");
        println!("cargo:rerun-if-changed={src}");
        if PathBuf::from(&src).exists() {
            shim.file(src);
        }
    }
    println!("cargo:rerun-if-env-changed=SHERPA_INCLUDE_DIR");
    println!("cargo:rerun-if-env-changed=ORT_INCLUDE_DIR");
    let headers =
        PathBuf::from(std::env::var_os("SHERPA_INCLUDE_DIR").unwrap_or_else(|| "vendor".into()));
    println!(
        "cargo:rerun-if-changed={}",
        headers.join("sherpa-onnx/c-api/c-api.h").display()
    );
    shim.include(headers);
    if let Ok(dir) = std::env::var("ORT_INCLUDE_DIR") {
        shim.include(dir);
    }
    shim.warnings(true).compile("tang_ffi");
    // Keep the shim before its dependencies for linkers using --as-needed.
    for lib in ["libsecret-1", "pangocairo"] {
        pkg_config::probe_library(lib).unwrap();
    }
    println!("cargo:rustc-link-lib=dl");
}
