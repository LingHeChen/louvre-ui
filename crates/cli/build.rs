use flate2::{Compression, write::ZlibEncoder};
use std::{env, fs, io::Write, path::PathBuf};

mod kit;
#[path = "../runtime_config.rs"]
mod runtime_config;

fn cache_abi() -> std::io::Result<()> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for path in [
        "../../Cargo.lock",
        "../core/src/bundle.rs",
        "src/optimize/graph.rs",
        "src/optimize/exports.rs",
        "src/optimize/strings.rs",
        "src/optimize/syntax.rs",
        "src/optimize/incremental.rs",
        "src/package/payload.rs",
        "src/package/payload/compression.rs",
        "src/native.rs",
    ] {
        println!("cargo:rerun-if-changed={path}");
        hash.update(Sha256::digest(fs::read(path)?));
    }
    hash.update(env::var("TARGET").unwrap());
    println!("cargo:rustc-env=LOUVRE_CACHE_ABI={:x}", hash.finalize());
    Ok(())
}

fn main() {
    let _ = option_env!("LOUVRE_BUILD_INPUT");
    cache_abi().expect("cache fingerprint");
    runtime_config::configure();
    let enabled = |protocol: &str| env::var_os(format!("CARGO_FEATURE_NET_{protocol}")).is_some();
    let streams = ["TCP", "UDP", "WS", "SSE"].into_iter().any(enabled);
    println!("cargo:rustc-check-cfg=cfg(louvre_network)");
    println!("cargo:rustc-check-cfg=cfg(louvre_streams)");
    if streams {
        println!("cargo:rustc-cfg=louvre_streams")
    }
    if streams || enabled("HTTP") {
        println!("cargo:rustc-cfg=louvre_network")
    }
    kit::build().expect("could not assemble runtime sources");
    println!(
        "cargo:rustc-env=LOUVRE_TARGET={}",
        env::var("TARGET").unwrap()
    );
    println!("cargo:rerun-if-env-changed=LOUVRE_NATIVE_DIR");
    println!("cargo:rerun-if-env-changed=LOUVRE_RUNTIME_ARCHIVE");
    println!("cargo:rustc-check-cfg=cfg(louvre_runners)");
    if let Some(path) = env::var_os("LOUVRE_RUNTIME_ARCHIVE").map(PathBuf::from) {
        assert!(
            path.is_absolute() && path.is_file(),
            "expected absolute path to the runtime archive"
        );
        assert!(
            env::var_os("LOUVRE_TEMPLATE").is_none(),
            "a template must never include other templates"
        );
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-cfg=louvre_runners");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(louvre_workers)");
    let folder = env::var_os("LOUVRE_NATIVE_DIR").map(PathBuf::from);
    if folder.is_some() {
        println!("cargo:rustc-cfg=louvre_workers");
    }
    for name in ["sqlite", "regex"] {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{name}.z"));
        let mut compressed = Vec::new();
        let mut length = 0;
        if let Some(dir) = &folder {
            let suffix = if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
                ".exe"
            } else {
                ""
            };
            let path = dir.join(format!("louvre-{name}{suffix}"));
            println!("cargo:rerun-if-changed={}", path.display());
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            length = bytes.len();
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&bytes).unwrap();
            compressed = encoder.finish().unwrap();
        }
        println!(
            "cargo:rustc-env=LOUVRE_{}_BYTES={length}",
            name.to_ascii_uppercase()
        );
        use sha2::{Digest, Sha256};
        println!(
            "cargo:rustc-env=LOUVRE_{}_IMAGE={:x}",
            name.to_ascii_uppercase(),
            Sha256::digest(&compressed)
        );
        if fs::read(&out).ok().as_deref() != Some(&compressed) {
            fs::write(out, compressed).unwrap();
        }
    }
}
