use super::{File, Metadata, Path, Payload, Result};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};

const RUNNER: &str = "LouvreRuntime";
const DATA: &str = "Resources/application.louvre";

pub fn embedded() -> Result<Option<Payload>> {
    let exe = std::env::current_exe()?;
    let Some(dir) = exe.parent().and_then(Path::parent) else {
        return Ok(None);
    };
    if exe.file_name().is_none_or(|s| s != RUNNER) || !exe.ends_with("Contents/MacOS/LouvreRuntime")
    {
        return Ok(None);
    }
    let payload =
        Payload::read(&mut File::open(dir.join(DATA))?)?.ok_or("missing application data")?;
    Ok(Some(payload))
}

pub fn replaceable(out: &Path, format: &str) -> Result<bool> {
    if format == "dmg" {
        return Ok(out.is_file()
            && Command::new("/usr/bin/hdiutil")
                .arg("imageinfo")
                .arg(out)
                .output()?
                .status
                .success());
    }
    let contents = out.join("Contents");
    Ok(out.is_dir()
        && contents.join("MacOS").join(RUNNER).is_file()
        && contents.join(DATA).is_file()
        && Payload::read(&mut File::open(contents.join(DATA))?)?.is_some())
}

fn checked(command: &mut Command) -> Result<()> {
    let result = command.output()?;
    if !result.status.success() {
        return Err(format!(
            "{} failed ({}): {}",
            command.get_program().to_string_lossy(),
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        )
        .into());
    }
    Ok(())
}

pub fn write(out: &Path, format: &str, info: &Metadata, bytes: &[u8], runner: &[u8]) -> Result<()> {
    if format == "app" {
        return app(out, info, bytes, runner);
    }
    let mount = out.parent().ok_or("missing build directory")?.join("image");
    fs::create_dir(&mount)?;
    app(
        &mount.join(format!("{}.app", info.name)),
        info,
        bytes,
        runner,
    )?;
    symlink("/Applications", mount.join("Applications"))?;
    checked(
        Command::new("/usr/bin/hdiutil")
            .args([
                "create", "-quiet", "-format", "UDZO", "-fs", "HFS+", "-volname",
            ])
            .arg(&info.name)
            .arg("-srcfolder")
            .arg(&mount)
            .arg(out),
    )
}

fn app(out: &Path, info: &Metadata, bytes: &[u8], runner: &[u8]) -> Result<()> {
    let contents = out.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    fs::create_dir_all(&macos)?;
    fs::create_dir(&resources)?;
    let exe = macos.join(RUNNER);
    fs::write(&exe, runner)?;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755))?;
    fs::write(contents.join(DATA), bytes)?;
    fs::write(
        resources.join("Louvre UI licenses.txt"),
        super::super::LICENSES,
    )?;
    let name = info
        .name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let v = louvre_plugins::Version::parse(&info.version)?;
    let version = format!("{}.{}.{}", v.major, v.minor, v.patch);
    let identifier = &info.identifier;
    fs::write(
        contents.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>{name}</string>
<key>CFBundleDisplayName</key><string>{name}</string>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleExecutable</key><string>{RUNNER}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#
        ),
    )?;
    // Local ad-hoc signature. No identity, keychain or network service used.
    checked(
        Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-", "--timestamp=none"])
            .arg(out),
    )?;
    checked(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(out),
    )
}
