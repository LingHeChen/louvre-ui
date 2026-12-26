use super::*;

#[test]
fn coalescing_requires_identical_sdk_sources_and_workspace_inputs() -> Result<()> {
    let host = tempfile::tempdir()?;
    let foreign = tempfile::tempdir()?;
    crate::package::unpack_test_sources(host.path())?;
    crate::package::unpack_test_sources(foreign.path())?;
    let kit = host.path();
    let checkout = foreign.path();
    let sdk = checkout.join("crates/native-sdk");
    let worker = checkout.join("extensions/csv");
    let manifest = worker.join("Cargo.toml");
    let original = fs::read_to_string(&manifest)?;

    assert!(matches_sdk(kit, checkout, &sdk)?);
    assert!(!matches_sdk(kit, kit, &sdk)?);
    for name in ["src/lib.rs", "Cargo.toml"] {
        let file = sdk.join(name);
        let clean = fs::read(&file)?;
        fs::write(&file, b"changed")?;
        share(kit, checkout, &worker)?;
        assert_eq!(fs::read_to_string(&manifest)?, original);
        fs::write(file, clean)?;
    }
    fs::write(sdk.join("build.rs"), "fn main(){}")?;
    assert!(!matches_sdk(kit, checkout, &sdk)?);
    fs::remove_file(sdk.join("build.rs"))?;

    let workspace = checkout.join("Cargo.toml");
    let clean = fs::read_to_string(&workspace)?;
    for replaced in [
        clean.replace(env!("CARGO_PKG_VERSION"), "0.0.1"),
        clean.replace("serde_json = \"1\"", "serde_json = \"2\""),
    ] {
        assert_ne!(replaced, clean);
        fs::write(&workspace, replaced)?;
        assert!(!matches_sdk(kit, checkout, &sdk)?);
    }
    fs::write(&workspace, clean)?;
    share(kit, checkout, &worker)?;
    let updated: toml::Table = toml::from_str(&fs::read_to_string(&manifest)?)?;
    let path = updated["dependencies"]["louvre-native"]["path"]
        .as_str()
        .unwrap();
    assert_eq!(
        Path::new(path).canonicalize()?,
        kit.join("crates/native-sdk").canonicalize()?
    );
    Ok(())
}
