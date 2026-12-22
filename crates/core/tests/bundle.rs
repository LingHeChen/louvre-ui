use louvre_ui::{Bundle, Event, Host, Result, Runtime};

fn package(body: &str) -> Result<Bundle> {
    Bundle::new(
        "src/main.luau",
        [
            (
                "src/main.luau".into(),
                r#"local widget = require("./parts/button")
assert(widget == require("./parts/../parts/button.luau"))
return widget()"#
                    .into(),
            ),
            ("src/parts/button.luau".into(), body.into()),
            ("src/labels.luau".into(), "return { label = 'hits' }".into()),
        ],
    )
    .map(|b| b.with_debug(true))
}

const BUTTON: &str = r#"local ui = require("@sdk/ui")
local label = require("../labels").label
local count = ui.state(0, "taps")
return function()
    return ui.Button {
        id = "tap", text = ui.binding(function() return label .. count:get() end),
        onClick = function() count:set(count:get() + 1) end,
    }
end"#;

#[test]
fn project_reload_caches_once_and_keeps_last_good_tree_on_failure() -> Result<()> {
    let mut app = Host::new().load_bundle(package(BUTTON)?)?;
    let location = app.frame().find("tap").unwrap().location.as_deref();
    assert_eq!(location, Some("src/parts/button.luau:5"));
    app.dispatch("tap", Event::Press)?;
    let syntax = app
        .reload_bundle(package(
            "local ui = require('ui')\nreturn ui.Text { id = }",
        )?)
        .unwrap_err()
        .to_string();
    assert!(
        syntax.contains("src/parts/button.luau:2") && syntax.contains("id = }"),
        "{syntax}"
    );
    app.dispatch("tap", Event::Press)?;
    app.reload_bundle(package(&BUTTON.replace("+ 1", "+ 3"))?)?;
    app.dispatch("tap", Event::Press)?;
    assert_eq!(app.frame().find("tap").unwrap().text, "hits5");
    Ok(())
}

#[test]
fn user_code_errors_name_the_faulty_file_line_and_expression() -> Result<()> {
    let host = Host::new();
    let bad_style = BUTTON.replace("id = ", "style = { opacity = 2 }, id = ");
    let err = host
        .load_bundle(package(&bad_style)?)
        .err()
        .unwrap()
        .to_string();
    assert!(
        err.contains("src/parts/button.luau:5") && err.contains("opacity"),
        "{err}"
    );
    let mut app = host.load_bundle(package(
        &BUTTON.replace("count:set(count:get() + 1)", "error('boom')"),
    )?)?;
    let err = app.dispatch("tap", Event::Press).unwrap_err().to_string();
    assert!(
        err.contains("src/parts/button.luau:7") && err.contains("error('boom')"),
        "{err}"
    );
    assert!(
        Runtime::load("return require('ui').Text{}")?
            .frame()
            .root
            .location
            .is_none()
    );
    Ok(())
}

#[test]
fn no_ambient_imports_global_writes_or_internal_sdk_access() -> Result<()> {
    for request in [
        "../outside",
        "./../../secret",
        "@sdk/runtime",
        "./runtime/reactivity",
        "os",
        "/etc/passwd",
        ".\\lib",
    ] {
        assert!(
            Runtime::load(&format!("return require([[{request}]])")).is_err(),
            "{request}"
        );
    }
    assert!(Runtime::load("hacked = 1; return require('ui').Div{}").is_err());
    assert!(Runtime::load("require('ui').Button=1; return require('ui').Div{}").is_err());
    for (code, expected) in [
        ("return require('../main')", "cyclic"),
        ("return nil", "must return"),
    ] {
        let err = Host::new()
            .load_bundle(package(code)?)
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains(expected), "{err}");
    }
    for path in [
        "../lib.luau",
        "a//b.luau",
        "C:/os.luau",
        "/abs.luau",
        "a.lua",
    ] {
        assert!(Bundle::new(path, [(path.to_owned(), "return 1".into())]).is_err());
    }
    assert!(Bundle::single("x".repeat(Bundle::MAX_BYTES + 1)).is_err());
    Ok(())
}

#[test]
fn nested_validation_points_to_the_leaf_control() -> Result<()> {
    let source = "local ui=require('ui')\nreturn ui.Column {\n ui.Row {\n  ui.Text {style={opacity=2}},\n },\n}";
    let error = Host::new()
        .load_bundle(Bundle::single(source)?.with_debug(true))
        .err()
        .unwrap()
        .to_string();
    assert!(error.starts_with("app.luau:4  ui.Text"), "{error}");
    Ok(())
}
