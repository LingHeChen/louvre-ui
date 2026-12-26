//! A registry is an index and immutable sibling archives. No remote shell,
//! git client, lifecycle commands, arbitrary extraction or lazy runtime fetch.
use super::{
    Pin, Result, Source,
    archive::{self, MAX_ARCHIVE},
    check_digest, ensure_name,
};
use semver::Version;
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path, time::Duration};
use url::Url;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    format: u32,
    package: Vec<Record>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    name: String,
    version: String,
    sha256: String,
    file: String,
    #[serde(default)]
    native: bool,
}

pub fn filename(file: &str) -> Result<()> {
    if file.len() > 180
        || !file.ends_with(".lvpk")
        || file.starts_with('.')
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
    {
        return Err(format!("expected a sibling .lvpk archive, got {file:?}").into());
    }
    Ok(())
}

pub(super) fn is_local(index: &str) -> bool {
    !index.contains("://")
}

fn read(
    root: &Path,
    index: &str,
    file: Option<&str>,
    limit: usize,
    offline: bool,
) -> Result<Vec<u8>> {
    if let Some(file) = file {
        filename(file)?
    }
    if is_local(index) {
        let index = root.join(index);
        let path = match file {
            None => index,
            Some(file) => index
                .parent()
                .ok_or("invalid registry location")?
                .join(file),
        };
        return archive::read_file(&path, limit);
    }
    let url = Url::parse(index)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("registry needs an HTTPS URL without credentials, query or fragment".into());
    }
    if offline {
        return Err("offline mode, locked package absent from cache".into());
    }
    let url = if let Some(file) = file {
        url.join(file)?
    } else {
        url
    };
    https(url.as_str(), limit)
}

pub(super) fn https(url: &str, limit: usize) -> Result<Vec<u8>> {
    let config = ureq::Agent::config_builder()
        .user_agent(concat!("louvre/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .max_redirects(4)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build();
    let agent: ureq::Agent = config.into();
    // No partial downloads are cached. Retry transient read failures only,
    // never certificate, size, validation or checksum failures.
    let fetch = || -> std::result::Result<Vec<u8>, ureq::Error> {
        agent
            .get(url)
            .call()?
            .body_mut()
            .with_config()
            .limit(limit as u64)
            .read_to_vec()
    };
    let mut retries = 0;
    loop {
        match fetch() {
            Ok(bytes) => return Ok(bytes),
            Err(
                ureq::Error::Io(_)
                | ureq::Error::ConnectionFailed
                | ureq::Error::StatusCode(502..=504),
            ) if retries < 2 => {
                retries += 1;
                std::thread::sleep(Duration::from_millis(300 * retries));
            }
            Err(ureq::Error::StatusCode(403 | 429))
                if url.starts_with("https://api.github.com/") =>
            {
                return Err(format!("GitHub API denied or rate-limited {url}, retry later or install with an existing lockfile").into());
            }
            Err(ureq::Error::StatusCode(404))
                if url.starts_with("https://api.github.com/repos/")
                    || url.starts_with("https://codeload.github.com/") =>
            {
                return Err(format!("GitHub returned 404 for {url}, check the public repository, release tag or commit").into());
            }
            Err(error) => return Err(format!("fetch {url}: {error}").into()),
        }
    }
}

pub fn index(root: &Path, location: &str, offline: bool) -> Result<Vec<(String, Version, Pin)>> {
    let data = read(root, location, None, 1024 * 1024, offline)?;
    records(location, &data)
}

pub(super) fn records(location: &str, data: &[u8]) -> Result<Vec<(String, Version, Pin)>> {
    let index: Index = toml::from_str(std::str::from_utf8(data)?)?;
    if index.format != 1 || index.package.len() > 4096 {
        return Err("invalid registry format or size".into());
    }
    let mut seen = BTreeSet::new();
    let mut records = Vec::new();
    for r in index.package {
        ensure_name(&r.name)?;
        let version = Version::parse(&r.version)?;
        filename(&r.file)?;
        check_digest(&r.sha256)?;
        if !seen.insert((r.name.clone(), version.clone())) {
            return Err(format!("duplicate {} {version} in index", r.name).into());
        }
        records.push((
            r.name,
            version,
            Pin {
                version: r.version,
                sha256: r.sha256,
                source: Source::Registry(location.into()),
                native: r.native,
                artifact: Some(r.file),
                github: None,
            },
        ));
    }
    records.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(records)
}

pub fn archive(root: &Path, location: &str, pin: &Pin, offline: bool) -> Result<Vec<u8>> {
    let file = pin
        .artifact
        .as_deref()
        .ok_or("missing registry filename in lockfile")?;
    read(root, location, Some(file), MAX_ARCHIVE, offline)
}
