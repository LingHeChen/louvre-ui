//! Platform containers for the native runtime. No target compiler is needed.
use super::{Metadata, Payload, Result};
use std::{fs::File, path::Path};

#[cfg(target_os = "macos")]
const NATIVE: &str = "app";
#[cfg(windows)]
const NATIVE: &str = "exe";
#[cfg(not(any(target_os = "macos", windows)))]
const NATIVE: &str = "bin";

pub fn format(request: Option<&str>, output: Option<&Path>) -> Result<&'static str> {
    let inferred = output
        .and_then(Path::extension)
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|s| matches!(s.as_str(), "app" | "dmg" | "exe"));
    if let (Some(explicit), Some(ext)) = (request, inferred.as_deref()) {
        let selected = if explicit == "native" {
            NATIVE
        } else {
            explicit
        };
        if selected != ext {
            return Err(format!("output extension .{ext} conflicts with format {selected}").into());
        }
    }
    match request.or(inferred.as_deref()) {
        None | Some("native") => Ok(NATIVE),
        Some(f) if f == NATIVE => Ok(NATIVE),
        #[cfg(target_os = "macos")]
        Some("dmg") => Ok("dmg"),
        Some(f) => Err(format!(
            "cannot build {f:?} on {}. Use {NATIVE} or run on the target OS.",
            std::env::consts::OS
        )
        .into()),
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{embedded, replaceable, write};

#[cfg(not(target_os = "macos"))]
pub fn embedded() -> Result<Option<Payload>> {
    Payload::read(&mut File::open(std::env::current_exe()?)?)
}

#[cfg(not(target_os = "macos"))]
pub fn replaceable(out: &Path, _format: &str) -> Result<bool> {
    Ok(out.is_file() && Payload::read(&mut File::open(out)?)?.is_some())
}

#[cfg(not(target_os = "macos"))]
pub fn write(out: &Path, _format: &str, _info: &Metadata, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut original = File::open(std::env::current_exe()?)?;
    let mut file = File::create_new(out)?;
    std::io::copy(&mut original, &mut file)?;
    file.write_all(bytes)?;
    #[cfg(windows)]
    gui_subsystem(&mut original, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    file.sync_all()?;
    Ok(())
}

/// The CLI uses the console. Only the generated GUI copy should request the
/// GUI subsystem. PE32 and PE32+ both place Subsystem at optional header + 68.
#[cfg(windows)]
fn gui_subsystem(original: &mut File, file: &mut File) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut header = [0u8; 64];
    original.rewind()?;
    original.read_exact(&mut header)?;
    let pe = u32::from_le_bytes(header[60..64].try_into()?) as u64;
    original.seek(SeekFrom::Start(pe))?;
    let mut signature = [0u8; 26];
    original.read_exact(&mut signature)?;
    if &header[..2] != b"MZ"
        || &signature[..4] != b"PE\0\0"
        || !matches!(
            u16::from_le_bytes(signature[24..26].try_into()?),
            0x10b | 0x20b
        )
    {
        return Err("unexpected Windows runtime image".into());
    }
    file.seek(SeekFrom::Start(pe + 24 + 68))?;
    file.write_all(&2u16.to_le_bytes())?;
    Ok(())
}
