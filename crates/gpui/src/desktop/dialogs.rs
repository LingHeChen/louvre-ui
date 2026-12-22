use super::*;
use gpui::{PathPromptOptions, PromptButton, PromptLevel};

fn selected(
    call: &DesktopCall,
    paths: Option<Vec<std::path::PathBuf>>,
    write: bool,
    multiple: bool,
) -> Result<Value> {
    if call.token.is_cancelled() {
        return Err(error("dialog cancelled"));
    }
    let Some(paths) = paths else {
        return Ok(if multiple { json!([]) } else { Value::Null });
    };
    if paths.len() > 256 {
        return Err(error("choose at most 256 files"));
    }
    let mut names = Vec::new();
    for path in paths {
        let name = path
            .to_str()
            .ok_or_else(|| error("expected a UTF-8 path"))?;
        if let Some(grant) = &call.grant {
            grant(&path, write)?;
        }
        names.push(name.to_owned());
    }
    Ok(if multiple {
        json!(names)
    } else {
        json!(names.first())
    })
}

pub(super) fn show(call: DesktopCall, w: &mut Window, cx: &mut Context<View>) {
    let req = &call.request;
    match req["op"].as_str() {
        Some("dialog.open" | "dialog.directory" | "dialog.openMany") => {
            let directory = req["op"] == "dialog.directory";
            let multiple = req["op"] == "dialog.openMany";
            let response = cx.prompt_for_paths(PathPromptOptions {
                directories: directory,
                files: !directory,
                multiple,
                prompt: req["label"].as_str().map(|s| s.to_owned().into()),
            });
            cx.spawn_in(w, async move |_, _| {
                let result = response
                    .await
                    .map_err(error)
                    .and_then(|r| r.map_err(error))
                    .and_then(|paths| selected(&call, paths, false, multiple));
                call.done.finish(result)
            })
            .detach();
        }
        Some("dialog.save") => {
            let Some(dir) = req["directory"]
                .as_str()
                .map(Path::new)
                .filter(|p| p.is_absolute())
            else {
                return call.fail("absolute initial directory required");
            };
            let name = req["name"].as_str();
            if name.is_some_and(|n| n.contains(['/', '\\', '\0']) || matches!(n, "." | "..")) {
                return call.fail("invalid suggested file name");
            }
            let response = cx.prompt_for_new_path(dir, name);
            cx.spawn_in(w, async move |_, _| {
                let result = response
                    .await
                    .map_err(error)
                    .and_then(|r| r.map_err(error))
                    .and_then(|path| selected(&call, path.map(|p| vec![p]), true, false));
                call.done.finish(result)
            })
            .detach();
        }
        Some("dialog.message" | "dialog.confirm") => {
            let confirm = req["op"] == "dialog.confirm";
            let mut buttons = vec![PromptButton::ok(
                req["ok"].as_str().unwrap_or("OK").to_owned(),
            )];
            if confirm {
                buttons.push(PromptButton::cancel(
                    req["cancel"].as_str().unwrap_or("Cancel").to_owned(),
                ));
            }
            let level = match req["level"].as_str() {
                Some("warning") => PromptLevel::Warning,
                Some("error") => PromptLevel::Critical,
                _ => PromptLevel::Info,
            };
            let Ok(message) = text(req, "message") else {
                return call.fail("invalid dialog message");
            };
            let response = w.prompt(level, message, req["detail"].as_str(), &buttons, cx);
            cx.spawn_in(w, async move |_, _| {
                call.done
                    .finish(response.await.map(|i| Value::Bool(i == 0)).map_err(error))
            })
            .detach();
        }
        _ => call.fail("unknown dialog operation"),
    }
}
