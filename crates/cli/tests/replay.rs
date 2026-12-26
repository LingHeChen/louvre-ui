use std::{fs, process::Command};

#[test]
fn json_inspection_reserves_stdout_even_when_scripts_print() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("logs.luau");
    let events = dir.path().join("events.json");
    fs::write(
        &app,
        r#"
        local ui = require("ui")
        print("启动", nil, true, 7)
        return ui.component{
            key="probe",
            onUnmount=function() print("cleanup") end,
            render=function()
                return ui.Button{id="go", text="Go", onClick=function()
                    print(setmetatable({}, {__tostring=function() return "clicked" end}))
                end}
            end,
        }"#,
    )
    .unwrap();
    fs::write(&events, r#"[{"op":"press","id":"go"}]"#).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_louvre"))
        .arg("inspect")
        .arg(&app)
        .arg("--json")
        .arg("--replay")
        .arg(events)
        .output()
        .unwrap();
    let log = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{log}");
    let frame: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(frame["nodes"][0]["id"], "go");
    assert!(log.contains("启动\tnil\ttrue\t7"), "{log}");
    assert!(log.contains("clicked") && log.contains("cleanup"), "{log}");

    let check = Command::new(env!("CARGO_BIN_EXE_louvre"))
        .arg("check")
        .arg(&app)
        .output()
        .unwrap();
    assert!(check.status.success());
    assert!(String::from_utf8(check.stdout).unwrap().contains("cleanup"));
}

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
