//! Version-matched source for an optional application-specific Cargo build.
//! Include only our build inputs. Do not walk the caller's project, vendor
//! third-party crates, or embed a native binary or the runner archive.
use flate2::{Compression, write::ZlibEncoder};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "LICENSE",
    "NOTICE.md",
    "docs/GPUI-APACHE-2.0.txt",
    "compat/xattr/Cargo.toml",
    "compat/xattr/src",
    "crates/capabilities.rs",
    "crates/runtime_config.rs",
    "crates/cli/build.rs",
    "crates/cli/kit.rs",
    "crates/cli/sdk",
    "crates/cli/templates",
    "crates/core/luau",
    "crates/gpui/build.rs",
    "examples/hello.luau",
    "demos/Cargo.toml",
    "demos/src/main.rs",
    "extensions/http",
    "extensions/streams",
    "extensions/tray",
    "extensions/sqlite/index.luau",
    "extensions/regex/index.luau",
    "packages/classic/LICENSE",
    "packages/classic/src",
    "packages/classic/types.luau",
    "packages/json/LICENSE",
    "packages/json/src",
    "packages/json/types.luau",
];
const CRATES: &[&str] = &[
    "crates/cli",
    "crates/core",
    "crates/gpui",
    "crates/native-sdk",
    "crates/plugins",
    "extensions/csv",
    "extensions/regex",
    "extensions/sqlite",
];

fn collect(root: &Path, rel: &str, files: &mut BTreeSet<String>) -> io::Result<()> {
    let input = root.join(rel);
    println!("cargo:rerun-if-changed={}", input.display());
    let ty = input.symlink_metadata()?.file_type();
    if ty.is_dir() {
        for entry in fs::read_dir(input)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let ty = entry.file_type()?;
            if name.starts_with('.') || matches!(name.as_str(), "target" | "tests" | "tests.rs") {
                continue;
            }
            if ty.is_dir()
                || (ty.is_file()
                    && matches!(
                        entry.path().extension().and_then(|s| s.to_str()),
                        Some("rs" | "lua" | "luau" | "toml")
                    ))
            {
                collect(root, &format!("{rel}/{name}"), files)?;
            }
        }
    } else {
        assert!(ty.is_file(), "expected a regular file for {rel}");
        files.insert(rel.to_owned());
    }
    Ok(())
}

fn archive() -> io::Result<Vec<u8>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = BTreeSet::new();
    for rel in INPUTS {
        collect(&root, rel, &mut files)?;
    }
    for package in CRATES {
        for path in ["Cargo.toml", "src"] {
            collect(&root, &format!("{package}/{path}"), &mut files)?;
        }
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    for name in files {
        let data = fs::read(root.join(&name))?;
        assert!(name.len() < 1024 && data.len() < 4 * 1024 * 1024);
        z.write_all(&(name.len() as u16).to_le_bytes())?;
        z.write_all(&(data.len() as u32).to_le_bytes())?;
        z.write_all(name.as_bytes())?;
        z.write_all(&data)?;
    }
    z.write_all(&0_u16.to_le_bytes())?;
    z.finish()
}

pub fn build() -> io::Result<()> {
    println!("cargo:rerun-if-changed=kit.rs");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("runtime-kit.z");
    let data = if env::var_os("CARGO_FEATURE_DESKTOP").is_some()
        && env::var_os("LOUVRE_TEMPLATE").is_none()
    {
        archive()?
    } else {
        Vec::new()
    };
    if fs::read(&output).ok().as_ref() != Some(&data) {
        fs::write(output, data)?;
    }
    Ok(())
}
