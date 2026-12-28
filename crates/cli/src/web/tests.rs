use super::*;
use crate::build_args::parse;
use std::ffi::OsString;
use tempfile::tempdir;

fn options(args: &[&str]) -> Result<Options> {
    parse(args.iter().map(OsString::from))
}

#[test]
fn target_is_explicit_and_does_not_swallow_other_flag_values() -> Result<()> {
    for flags in [
        "--web",
        "--format=web",
        "--target=web",
        "--format web",
        "--target web",
    ] {
        let mut args = vec!["some project"];
        args.extend(flags.split_ascii_whitespace());
        let opts = options(&args)?;
        assert_eq!(opts.format.as_deref(), Some("web"));
        assert_eq!(opts.input.as_deref(), Some(Path::new("some project")));
    }
    assert!(options(&["--name", "--web"])?.format.is_none());
    let native = options(&[
        "some project",
        "--optimize=size",
        "--link-native",
        "office",
        "--link-native=csv",
    ])?;
    assert_eq!(native.links, ["office", "csv"]);
    assert!(native.format.is_none());
    assert!(native.optimize.is_some_and(|mode| mode.custom()));
    for args in [
        "--web --target web",
        "--single-file",
        "--web --format exe",
        "--web --link-native demo",
        "--web --in-process=sqlite",
        "--web --optimize size",
        "--web --web",
    ] {
        assert!(
            options(&args.split_whitespace().collect::<Vec<_>>()).is_err(),
            "{args}"
        );
    }
    Ok(())
}

#[test]
fn browser_entry_is_pruned_and_only_public_values_and_assets_are_output() -> Result<()> {
    let temp = tempdir()?;
    let dir = temp.path();
    fs::create_dir(dir.join("src"))?;
    fs::write(
        dir.join("src/main.luau"),
        "return require('process') -- DESKTOP_ONLY",
    )?;
    fs::write(
        dir.join("src/web.luau"),
        r#"local ui=require("ui")
return ui.Text{require("./value")}"#,
    )?;
    fs::write(
        dir.join("src/value.luau"),
        r#"return "browser only </script><script>oops()""#,
    )?;
    fs::write(
        dir.join("louvre.toml"),
        r#"entry = "src/main.luau"
[env]
public = ["BANNER"]
[web]
entry = "src/web.luau"
lang = "zh-CN"
title = "<hey>&"
description = '"</script>'
assets = ["header.png"]
[web.files]
"manual.md" = "help.md"
"#,
    )?;
    fs::write(
        dir.join(".env"),
        "PRIVATE=do-not-copy\nBANNER=development-value\n",
    )?;
    fs::write(dir.join(".env.production"), "BANNER=production-value\n")?;
    fs::write(dir.join("header.png"), b"image bytes")?;
    fs::write(dir.join("help.md"), b"# Help")?;
    let app = Application::read(dir, &Options::default(), false, false)?;
    assert_eq!(app.bundle.files().len(), 2);
    let worker = app.worker()?;
    assert!(worker.contains("production-value") && worker.contains("browser only"));
    for private in ["do-not-copy", "development-value", "DESKTOP_ONLY"] {
        assert!(!worker.contains(private));
    }
    let preview = Application::read(dir, &Options::default(), false, true)?.worker()?;
    assert!(!preview.contains("do-not-copy"));
    assert!(preview.contains("development-value"));
    let files = app.render(false, None)?;
    assert_eq!(files["manual.md"], b"# Help");
    assert_eq!(
        files[&fingerprint("asset", "png", b"image bytes")],
        b"image bytes"
    );
    assert_eq!(files, app.render(false, None)?);
    let offline = app.render(true, None)?;
    assert_eq!(offline.len(), 1);
    let html = std::str::from_utf8(&offline["index.html"])?;
    assert!(html.contains("&lt;hey&gt;&amp;") && html.contains("&quot;&lt;/script&gt;"));
    assert!(!html.contains("</script><script>oops()"));
    assert!(!html.contains("connect-src 'self'"));
    assert!(html.contains("data:image/png;base64,"));
    assert!(html.contains("sha256-") && !html.contains("'unsafe-eval'"));
    Ok(())
}

#[test]
fn headless_and_desktop_keep_the_same_web_cache_keys() -> Result<()> {
    // Exercise both dependency graphs in CI. Comparing Value objects here
    // would miss differences in field order, which change filenames and gzip.
    let dir = tempdir()?;
    let entry = dir.path().join("hello.luau");
    fs::write(&entry, "return require('ui').Text{'hello'}")?;
    let app = Application::read(&entry, &Options::default(), false, false)?;
    let worker = app.worker()?;
    let encoded = worker
        .strip_prefix("\nconst program = JSON.parse(")
        .unwrap()
        .strip_suffix(&format!(");\n{WORKER}"))
        .unwrap();
    let program: String = serde_json::from_str(encoded)?;
    assert!(program.starts_with(r#"{"core":["#));
    assert!(program.contains(r#""app":{"name":"hello","identifier":"","version":"#));
    let files = app.render(false, None)?;
    let html = std::str::from_utf8(&files["index.html"])?;
    let config = html
        .split_once(r#"<script id="louvre-config" type="application/json">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let path = files.keys().find(|name| name.starts_with("app-")).unwrap();
    assert_eq!(
        config,
        format!(
            r#"{{"worker":{{"path":"{path}"}},"images":{{}},"downloads":{{"licenses.txt":"licenses.txt"}},"clipboard":false,"revision":null}}"#
        )
    );
    assert!(files[path].ends_with(worker.as_bytes()));
    Ok(())
}

#[test]
fn notices_follow_versioned_packages_reachable_from_the_browser_entry() -> Result<()> {
    let temp = tempdir()?;
    let dir = temp.path();
    fs::create_dir(dir.join("src"))?;
    fs::write(
        dir.join("louvre.toml"),
        "[dependencies]\nclassic = '1'\njson = '0.1'\n[web]\nentry = 'src/browser.luau'\n",
    )?;
    fs::write(dir.join("src/main.luau"), "return require('classic')")?;
    fs::write(
        dir.join("src/browser.luau"),
        "local ui = require('ui')\nlocal json = require('json')\nreturn ui.Text{json.encode({1})}",
    )?;
    deps::run(
        "sync",
        [dir.as_os_str().to_owned(), "--offline".into()].into_iter(),
    )?;
    let app = Application::read(dir, &Options::default(), false, false)?;
    assert!(app.licenses.contains("json 0.1.2\nCopyright (c) 2020 rxi"));
    assert!(!app.licenses.contains("classic 1.0.0"));
    assert_eq!(app.downloads["licenses.txt"], app.licenses.as_bytes());
    let all = Application::read(dir, &options(&["--web", "--optimize=none"])?, false, false)?;
    assert!(
        all.licenses
            .contains("classic 1.0.0\nCopyright (c) 2014, rxi")
    );
    Ok(())
}

#[test]
fn rejects_incompatible_imports_even_when_pruning_is_disabled_or_dynamic() -> Result<()> {
    let temp = tempdir()?;
    let input = temp.path().join("app.luau");
    for source in [
        "return require('fs')",
        "local p=require('@sdk/process')\nreturn p",
        "local ui=require('ui')\nlocal f=require('fs')\nreturn require(tostring(ui))",
    ] {
        fs::write(&input, source)?;
        for mode in ["auto", "none"] {
            let opts = options(&["--web", "--optimize", mode])?;
            let error = Application::read(&input, &opts, false, false)
                .err()
                .expect("incompatible import accepted");
            assert!(error.to_string().contains("unavailable on Web"), "{error}");
        }
    }
    Ok(())
}

#[test]
fn force_replaces_only_unmodified_builds() -> Result<()> {
    let temp = tempdir()?;
    let dir = temp.path().join("out");
    let first = Files::from([
        ("index.html".into(), b"one".to_vec()),
        ("old.js".into(), vec![]),
    ]);
    let next = Files::from([("index.html".into(), b"two".to_vec())]);
    output::site(&dir, first, false)?;
    assert!(output::site(&dir, next.clone(), false).is_err());
    output::site(&dir, next.clone(), true)?;
    assert!(!dir.join("old.js").exists());
    fs::write(dir.join("local"), "keep")?;
    assert!(output::site(&dir, next.clone(), true).is_err());
    assert_eq!(fs::read(dir.join("local"))?, b"keep");
    fs::remove_file(dir.join("local"))?;
    fs::write(dir.join("index.html"), "mine")?;
    assert!(output::site(&dir, next, true).is_err());
    assert_eq!(fs::read(dir.join("index.html"))?, b"mine");
    assert!(output::file(&dir.join("app.luau"), vec![], true).is_err());
    for invalid in [
        "../file.md",
        "secret.js",
        "data.svg",
        ".env",
        "LICENSES.txt",
        "x/y.md",
        "💡.md",
    ] {
        assert!(public_name(invalid).is_err(), "{invalid}");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_inputs_and_output_directories() -> Result<()> {
    use std::os::unix::fs::symlink;
    let temp = tempdir()?;
    let dir = temp.path();
    fs::write(dir.join("private"), "sensitive")?;
    symlink(dir.join("private"), dir.join("image.png"))?;
    assert!(project::assets(dir, &["image.png".into()]).is_err());
    symlink(dir, dir.join("dest"))?;
    assert!(output::site(&dir.join("dest"), Files::new(), true).is_err());
    Ok(())
}
