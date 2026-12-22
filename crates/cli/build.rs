use flate2::{Compression, write::ZlibEncoder};
use std::{env, fs, io::Write, path::PathBuf};

fn main() {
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
        if let Some(dir) = &folder {
            let suffix = if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
                ".exe"
            } else {
                ""
            };
            let path = dir.join(format!("louvre-{name}{suffix}"));
            println!("cargo:rerun-if-changed={}", path.display());
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&bytes).unwrap();
            compressed = encoder.finish().unwrap();
        }
        if fs::read(&out).ok().as_deref() != Some(&compressed) {
            fs::write(out, compressed).unwrap();
        }
    }
}
