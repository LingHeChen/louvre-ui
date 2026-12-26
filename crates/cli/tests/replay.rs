use std::{fs, process::Command};

#[test]
fn replays_input_and_timers_without_printing_fields() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("probe.luau");
    fs::write(
        &app,
        r#"
        local ui,task=require("ui"),require("task")
        local name=ui.state("")
        local done=ui.state(false)
        return ui.Column{
            ui.Input{id="name",model=name,onSubmit=function()
                async(function()
                    await(task.sleep(5))
                    done:set(name:get()=="私密文本")
                end)
            end},
            ui.Button{id="go",disabled=done,text="start",onClick=function() end},
        }
    "#,
    )
    .unwrap();
    let run = |events: &str, ok: bool| {
        let file = temp.path().join("case.json");
        fs::write(&file, events).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_louvre"))
            .arg("inspect")
            .arg(&app)
            .arg("--replay")
            .arg(&file)
            .arg("--json")
            .output()
            .unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.success(), ok, "{stderr}");
        assert!(!stdout.contains("私密文本") && !stderr.contains("私密文本"));
        if ok {
            serde_json::from_str::<serde_json::Value>(&stdout).unwrap();
        }
        stderr
    };
    run(
        r#"[{"op":"input","id":"name","text":"私密文本"},{"op":"submit","id":"name"},
        {"op":"expect","id":"go","disabled":true,"timeout_ms":2000},
        {"op":"expect","id":"gone","present":false}]"#,
        true,
    );
    let failed = run(r#"[{"op":"expect","id":"name","text":"私密文本"}]"#, false);
    assert!(failed.contains("step 1"));
    run(
        r#"[{"op":"expect","id":"x","present":false,"checked":true}]"#,
        false,
    );
    run(r#"[{"op":"expect","id":"x","timeout_ms":30001}]"#, false);
    run(r#"[{"op":"row","id":"x","index":0,"key":"no"}]"#, false);
    run(r#"[{"op":"press","id":"go","typo":true}]"#, false);
    run(r#"[]"#, false);
}
