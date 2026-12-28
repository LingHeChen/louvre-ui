//! Shared build flags. Parse once so flag values cannot switch targets.
use crate::{Result, optimize::Mode};
use std::{ffi::OsString, path::PathBuf};

#[derive(Default)]
pub(crate) struct Options {
    pub input: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub name: Option<String>,
    pub format: Option<String>,
    pub assets: Vec<String>,
    pub force: bool,
    pub single_file: bool,
    pub optimize: Option<Mode>,
    pub links: Vec<String>,
    pub in_process: Vec<String>,
}

pub(crate) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Options> {
    let mut opts = Options::default();
    while let Some(arg) = args.next() {
        let key = arg.to_str().ok_or("expected a UTF-8 argument")?;
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {key}"))?
                .into_string()
                .map_err(|_| format!("{key} must be UTF-8"))
        };
        match key {
            "-o" | "--out" | "--output" if opts.out.is_none() => opts.out = Some(value()?.into()),
            "--name" if opts.name.is_none() => opts.name = Some(value()?),
            "--format" if opts.format.is_none() => opts.format = Some(value()?),
            "--web" | "--format=web" | "--target=web" if opts.format.is_none() => {
                opts.format = Some("web".into())
            }
            "--target" if opts.format.is_none() => {
                if value()? != "web" {
                    return Err("expected --target web".into());
                }
                opts.format = Some("web".into());
            }
            "--single-file" if !opts.single_file => opts.single_file = true,
            "--asset" => opts.assets.push(value()?),
            "--force" if !opts.force => opts.force = true,
            "--link-native" => opts.links.push(value()?),
            "--in-process" => opts.in_process.push(value()?),
            s if s.starts_with("--in-process=") => opts.in_process.push(s[13..].to_owned()),
            s if s.starts_with("--link-native=") => opts.links.push(s[14..].to_owned()),
            "--optimize" if opts.optimize.is_none() => {
                opts.optimize = Some(Mode::parse(&value()?)?)
            }
            s if s.starts_with("--optimize=") && opts.optimize.is_none() => {
                opts.optimize = Some(Mode::parse(&s[11..])?)
            }
            s if !s.starts_with('-') && opts.input.is_none() => opts.input = Some(arg.into()),
            _ => return Err(format!("unexpected build argument: {key}").into()),
        }
    }
    if opts.format.as_deref() == Some("web") {
        if !opts.links.is_empty()
            || !opts.in_process.is_empty()
            || opts.optimize.is_some_and(|m| m.custom())
        {
            return Err("Web builds support --optimize=auto|none and no native linking".into());
        }
    } else if opts.single_file {
        return Err("--single-file requires --web".into());
    }
    Ok(opts)
}
