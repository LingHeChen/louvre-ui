use super::{Mode, Spec, commit};
use crate::Result;
use toml_edit::{Array, InlineTable};

#[derive(Default)]
pub(in crate::deps) struct Add {
    repo: Option<String>,
    mode: Option<Mode>,
    spec: Spec,
}

fn once<T>(field: &mut Option<T>, value: T) -> Result<()> {
    if field.replace(value).is_some() {
        return Err("duplicate or conflicting GitHub option".into());
    }
    Ok(())
}

impl Add {
    pub fn option(
        &mut self,
        arg: &str,
        value: &mut impl FnMut() -> Result<String>,
    ) -> Result<bool> {
        match arg {
            "--github" => once(&mut self.repo, value()?)?,
            "--source" => once(&mut self.mode, Mode::Source)?,
            "--prebuilt" => once(&mut self.mode, Mode::Prebuilt)?,
            "--mode" => once(
                &mut self.mode,
                match value()?.as_str() {
                    "prebuilt" => Mode::Prebuilt,
                    "source" => Mode::Source,
                    _ => return Err("GitHub mode must be prebuilt or source".into()),
                },
            )?,
            "--asset" => once(&mut self.spec.asset, value()?)?,
            "--tag" => once(&mut self.spec.tag, value()?)?,
            "--rev" => once(&mut self.spec.rev, value()?)?,
            "--subdir" => once(&mut self.spec.subdir, value()?)?,
            "--bin" => once(&mut self.spec.bin, value()?)?,
            "--features" => self
                .spec
                .features
                .extend(value()?.split(',').map(|s| s.trim().to_owned())),
            "--no-default-features" => once(&mut self.spec.default_features, false)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn normalize(&mut self, name: &mut Option<String>, has_other_source: bool) -> Result<()> {
        // Keep plain `add a/b` an invalid package name. A slash alone
        // must never turn a typo or a local path into a network request.
        if name.as_ref().is_some_and(|s| {
            s.starts_with("github.com/")
                || s.starts_with("https://github.com/")
                || s.contains('/') && (s.contains('@') || self.mode.is_some())
        }) {
            once(&mut self.repo, name.take().unwrap())?;
        }
        let Some(raw) = self.repo.take() else {
            if self.mode.is_some() || self.spec != Spec::default() {
                return Err(
                    "specify a GitHub package with --github owner/repo or github.com/owner/repo"
                        .into(),
                );
            }
            return Ok(());
        };
        if has_other_source {
            return Err("choose only one of --github, --path and --registry".into());
        }
        self.spec.mode = self.mode.unwrap_or_default();
        let path = raw
            .strip_prefix("https://github.com/")
            .or_else(|| raw.strip_prefix("github.com/"))
            .unwrap_or(&raw);
        let path = if let Some((path, reference)) = path.split_once('@') {
            if commit(reference) {
                once(&mut self.spec.rev, reference.into())?;
            } else {
                once(&mut self.spec.tag, reference.into())?;
            }
            path
        } else {
            path
        };
        let mut parts = path.splitn(3, '/');
        let owner = parts.next().unwrap_or_default();
        let repo = parts
            .next()
            .ok_or("expected github.com/owner/repository[@tag]")?;
        self.spec.github = format!("{owner}/{repo}");
        if let Some(dir) = parts.next() {
            once(&mut self.spec.subdir, dir.to_string())?;
        }
        self.spec.check()?;
        if name.is_none() {
            let short = self
                .spec
                .subdir
                .as_deref()
                .unwrap_or(repo)
                .rsplit('/')
                .next()
                .unwrap();
            *name = Some(short.to_ascii_lowercase());
        }
        Ok(())
    }

    pub fn enabled(&self) -> bool {
        !self.spec.github.is_empty()
    }

    pub fn insert(&self, rule: &mut InlineTable) {
        let s = &self.spec;
        rule.insert("github", s.github.as_str().into());
        rule.insert(
            "mode",
            match s.mode {
                Mode::Source => "source",
                Mode::Prebuilt => "prebuilt",
            }
            .into(),
        );
        for (k, v) in [
            ("tag", &s.tag),
            ("rev", &s.rev),
            ("subdir", &s.subdir),
            ("asset", &s.asset),
            ("bin", &s.bin),
        ] {
            if let Some(v) = v {
                rule.insert(k, v.as_str().into());
            }
        }
        if !s.features.is_empty() {
            let a: Array = s.features.iter().map(String::as_str).collect();
            rule.insert("features", a.into());
        }
        if let Some(flag) = s.default_features {
            rule.insert("default-features", flag.into());
        }
    }
}
