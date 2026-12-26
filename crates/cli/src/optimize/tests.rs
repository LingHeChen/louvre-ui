use super::*;
use louvre_ui::{Bundle, Host};

fn bundle(files: &[(&str, &str)]) -> Bundle {
    Bundle::new(
        "src/main.luau",
        files.iter().map(|(k, v)| (k.to_string(), v.to_string())),
    )
    .unwrap()
}
fn reduce(files: &[(&str, &str)]) -> Reduction {
    graph::reduce(
        &bundle(files),
        &BTreeSet::from(["src/main.luau".into()]),
        true,
        &Images::new(),
    )
    .unwrap()
}
fn works(r: &Reduction) {
    assert_eq!(r.fallback, None);
    let mut rt = Host::new().load_bundle(r.bundle.clone()).unwrap();
    rt.poll().unwrap();
    assert!(rt.frame().stats.nodes > 0);
    rt.unmount().unwrap();
}

#[test]
fn closures_and_their_exclusive_imports_are_absent_from_real_bytecode() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"
            local ui, m = require("ui"),require "./math"
            -- require("./orphan")
            local note=[==[ require("fake") ]==]
            assert(m.add(1,2)==3)
            return ui.Text{note}"#,
        ),
        (
            "src/math.luau",
            r#"
            local function hidden(a:number) return a+1 end
            local function unused() return require("./heavy") end
            local function inc(n) return hidden(n) end
            return {add=function(a,b) return inc(a)+b-1 end, gone=unused,
                ["extra"]=function() return "SHOULD_BE_ABSENT" end,}"#,
        ),
        ("src/heavy.luau", "error('unused')"),
        ("src/orphan.luau", "error('unreachable')"),
    ]);
    works(&r);
    assert_eq!(r.bundle.files().len(), 2);
    assert_eq!(r.functions["src/math.luau"].len(), 2);
    assert_eq!(r.aliases["src/math.luau"], ["export gone"]);
    assert!(r.bundle.files()["src/math.luau"].contains("function inc"));
    let bytes = r.bundle.compile_native().unwrap();
    assert!(!String::from_utf8_lossy(&bytes["src/math.luau"]).contains("SHOULD_BE_ABSENT"));
}

#[test]
fn observed_fields_grow_when_later_modules_revisit_a_dependency() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"local a=require("./a"); local other = require("./z"); assert(a.one()==1 and other==2); return require("ui").Text{"ok"}"#,
        ),
        (
            "src/a.luau",
            r#"local M = {}
function M.one() return 1 end
M.two = function() return M.helper() end
function M.helper() return require("./late") end
function M.gone() return require("./orphan") end
return M"#,
        ),
        ("src/late.luau", "return 2"),
        ("src/z.luau", r#"return require("./a")["two"]()"#),
        ("src/orphan.luau", "return 99"),
    ]);
    works(&r);
    assert_eq!(r.bundle.files().len(), 4);
    assert_eq!(r.functions["src/a.luau"], ["export gone"]);
    assert!(r.bundle.files().contains_key("src/late.luau"));
}

#[test]
fn escapes_and_ordinary_initializers_preserve_semantics() {
    let module = r#"local function init() error("initializer was executed") end
return {a=function() return 1 end,b=function() return 2 end, side=init()}"#;
    for expr in [
        "local alias=m; return alias.b()",
        "return m[name]()",
        "return pairs(m)",
        "return m:b()",
        "return m",
        "return m()",
    ] {
        let main = format!(r#"local m=require("./lib"); {expr}"#);
        let r = reduce(&[("src/main.luau", &main), ("src/lib.luau", module)]);
        assert_eq!(r.bundle.files()["src/lib.luau"], module);
    }
    let r = reduce(&[
        ("src/main.luau", r#"return require("./lib").a()"#),
        ("src/lib.luau", module),
    ]);
    let code = &r.bundle.files()["src/lib.luau"];
    assert!(code.contains("side=init()") && code.contains("initializer was executed"));
    assert!(!code.contains("return 2"));
}

#[test]
fn literal_secondary_windows_are_roots_dynamic_entries_and_loaders_keep_all() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"local w=require("@sdk/window")
            local function show() w.open("src/secondary.luau") end
            return {onClick=show}"#,
        ),
        ("src/secondary.luau", r#"return require("./child")"#),
        ("src/child.luau", "return {}"),
        ("src/extra.luau", "return {}"),
    ]);
    assert_eq!(r.fallback, None);
    assert!(r.bundle.files().contains_key("src/child.luau"));
    assert!(r.edges.iter().any(|e| e.kind == "window" && e.line == 2));
    assert_eq!(r.bundle.files().len(), 3);
    for main in [
        "return require(name)",
        "local r=require; return r(name)",
        "return require('window').open(path)",
        "return require('window').open",
        "local w = require('window');return w[op](path)",
        "local x=getfenv(); return x.require(path)",
        "return require('host').call('native.call',operation)",
        "local t=require('task'); return t.run(kind,value)",
        "return require('./a'..name)",
        "return require('./\\097')",
    ] {
        let r = reduce(&[("src/main.luau", main), ("src/extra.luau", "return {}")]);
        assert!(r.fallback.is_some(), "missed {main}");
        assert_eq!(r.bundle.files().len(), 2);
    }
}

#[test]
fn shared_plugin_entries_preserve_all_observed_exports() {
    let source = bundle(&[
        ("src/main.luau", "return require('./m').a()"),
        ("src/other.luau", "return require('./m').b()"),
        (
            "src/m.luau",
            "return {a=function() return 1 end,b=function() return 2 end,c=function() return 3 end}",
        ),
        ("src/excluded.luau", "return 123"),
    ]);
    let r = graph::reduce(
        &source,
        &BTreeSet::from(["src/main.luau".into(), "src/other.luau".into()]),
        true,
        &Images::new(),
    )
    .unwrap();
    assert_eq!(r.functions["src/m.luau"], ["export c"]);
    assert_eq!(r.bundle.files().len(), 3);
    assert_eq!(source.files().len(), 4);
}

#[test]
fn reachable_package_files_and_import_aliases_use_the_runtime_resolver() {
    let source = bundle(&[
        (
            "src/main.luau",
            "local l=require('@pkg/lib'); assert(l.value()==42);return require('ui').Text{'ok'}",
        ),
        (
            "packages/lib/src/a.luau",
            "return {value=function() return require('./helper') end}",
        ),
        ("packages/lib/src/helper.luau", "return require('leaf')"),
        ("packages/lib/src/unseen.luau", "error('not used')"),
        ("packages/leaf/lib.luau", "return 42"),
        ("packages/unseen/a.luau", "return {}"),
    ])
    .with_imports(BTreeMap::from([
        (
            "".into(),
            BTreeMap::from([
                ("lib".into(), "packages/lib/src/a.luau".into()),
                ("unseen".into(), "packages/unseen/a.luau".into()),
            ]),
        ),
        (
            "lib".into(),
            BTreeMap::from([("leaf".into(), "packages/leaf/lib.luau".into())]),
        ),
        ("leaf".into(), BTreeMap::new()),
        ("unseen".into(), BTreeMap::new()),
    ]))
    .unwrap();
    let roots = BTreeSet::from([source.entry().to_owned()]);
    let r = graph::reduce(&source, &roots, true, &Images::new()).unwrap();
    works(&r);
    assert_eq!(r.bundle.files().len(), 4);
    assert_eq!(r.bundle.imports().len(), 3);
    assert!(!r.bundle.imports()[""].contains_key("unseen"));
    assert_eq!(
        graph::reduce(&source, &roots, false, &Images::new())
            .unwrap()
            .bundle,
        source
    );
}

#[test]
fn frozen_exports_preserve_reads_and_cannot_rewrite_a_shadowed_freeze() {
    for code in [
        "return table.freeze({a=function() return 1 end,b=function() return 2 end})",
        "local api={};function api.a() return 1 end; function api.b() return 2 end;return table.freeze(api)",
        "local api={a=function() return 1 end};api.b=function() return 2 end;return api",
    ] {
        let r = reduce(&[
            (
                "src/main.luau",
                r#"local m:any=require("./lib");assert(m["a"]()==1);return require("ui").Text{"ok"}"#,
            ),
            ("src/lib.luau", code),
        ]);
        works(&r);
        assert_eq!(r.functions["src/lib.luau"], ["export b"], "{code}");
    }
    let code = r#"local table={freeze=function(api) return {a=api.b} end}
        return table.freeze({a=function() return 1 end,b=function() return 2 end})"#;
    let r = reduce(&[
        (
            "src/main.luau",
            r#"assert(require("./lib").a()==2);return require("ui").Text{"ok"}"#,
        ),
        ("src/lib.luau", code),
    ]);
    works(&r);
    assert_eq!(r.bundle.files()["src/lib.luau"], code);
}

#[test]
fn closure_removal_cannot_hide_side_effects_or_recursive_reads() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"local m=require("./lib");assert(m.a(3)==7 and m.count==1);return require("ui").Text{"ok"}"#,
        ),
        (
            "src/lib.luau",
            r#"
            local n=0
            local function track() n+=1 return true end
            local function rec(k) if k==0 then return 4 else return 1+rec(k-1) end end
            local function dead() return dead() end
            return {side=track(),a=rec,b=dead,count=n}
        "#,
        ),
    ]);
    works(&r);
    assert_eq!(r.functions["src/lib.luau"], ["local dead"]);
    assert_eq!(r.aliases["src/lib.luau"], ["export b"]);
    assert!(r.bundle.files()["src/lib.luau"].contains("side=track()"));
}

#[test]
fn unknown_loader_bindings_never_prune_a_runtime_path() {
    for source in [
        "local function pcall(f,name) return f('./extra') end;return pcall(require,'./x')",
        "local function use(require) return require('./x') end;return use(require)",
        "local name='./extra'; name=runtime(); return (require)(name)",
        "return require('host').task('key','std.ui',data,done)",
        "return require('host').acquire('key','std.binding',data)",
        "return require('desktop').request('window.open',data)",
        "return require('window').open",
        "return require(\u{60}./{id}\u{60})",
    ] {
        let r = reduce(&[("src/main.luau", source), ("src/extra.luau", "return {}")]);
        assert!(r.fallback.is_some(), "{source}");
        assert_eq!(r.bundle.files().len(), 2);
        assert_eq!(r.sdk, BTreeSet::from(["*".into()]));
    }
}

fn worker(program: Program) -> crate::native::Image {
    crate::native::Image {
        program,
        methods: BTreeSet::from(["read".into()]),
        approval: None,
    }
}

#[test]
fn raw_worker_calls_follow_literal_names_and_widen_only_the_worker_set() {
    let workers = Images::from([
        ("db".into(), worker(Program::External("AQ==".into()))),
        ("other".into(), worker(Program::External("Ag==".into()))),
        ("http".into(), worker(Program::Service("http".into()))),
    ]);
    for (call, expected) in [
        (
            "host.call('native.call',{package='db',method='read'})",
            vec!["db"],
        ),
        (
            "host.task('key','native.task',{package='other'},cb)",
            vec!["other"],
        ),
        ("host.call('native.call',request)", vec!["db", "other"]),
        (
            "host.call('native.batch',{package='db',calls={{method='read'}}})",
            vec!["db"],
        ),
        (
            "require('task').run('native.prewarm',{package='other'})",
            vec!["other"],
        ),
        (
            "require('task').run('native.batchAsync',{package='d'..'b',calls={}})",
            vec!["db"],
        ),
        (
            "host.task('key','native.task',{package=name},cb)",
            vec!["db", "other"],
        ),
        (
            "host.call('native.call',{package='db',[key]=data})",
            vec!["db", "other"],
        ),
    ] {
        let source = format!("local host=require('host')\nreturn {call}");
        let mut files = vec![
            ("src/main.luau".to_string(), source),
            ("src/unrelated.luau".into(), "return 123".into()),
        ];
        let mut imports = louvre_ui::Imports::new();
        let mut root = BTreeMap::new();
        for name in workers.keys() {
            let entry = format!("packages/{name}/src/index.luau");
            files.push((entry.clone(), "return {}".into()));
            root.insert(name.clone(), entry);
            imports.insert(name.clone(), BTreeMap::new());
        }
        imports.insert(String::new(), root);
        let source = Bundle::new("src/main.luau", files)
            .unwrap()
            .with_imports(imports)
            .unwrap();
        let r = graph::reduce(
            &source,
            &BTreeSet::from([source.entry().to_owned()]),
            true,
            &workers,
        )
        .unwrap();
        assert_eq!(r.fallback, None, "{call}");
        assert_eq!(
            r.bundle.imports()[""].keys().collect::<Vec<_>>(),
            expected,
            "{call}"
        );
        assert_eq!(r.bundle.files().len(), expected.len() + 1);
        assert_eq!(
            r.edges
                .iter()
                .filter(|e| e.kind.ends_with("worker") && e.line == 2)
                .count(),
            expected.len()
        );
    }
}

#[test]
fn only_identical_native_images_share_bytes() {
    let workers = Images::from([
        ("first".into(), worker(Program::External("AQ==".into()))),
        ("another".into(), worker(Program::External("Ag==".into()))),
        ("second".into(), worker(Program::External("AQ==".into()))),
        ("http".into(), worker(Program::Service("http".into()))),
    ]);
    assert_eq!(
        identical_workers(workers.iter()),
        BTreeMap::from([("second".into(), "first".into())])
    );
}

#[test]
fn capabilities_follow_standard_library_and_service_dependencies() {
    let uses = BTreeSet::from(["path".into(), "fs".into(), "shortcut".into()]);
    let caps = capabilities(&uses, &Images::new());
    assert_eq!(
        caps,
        BTreeSet::from(
            ["path", "fs", "env", "base64", "shortcut", "desktop", "uuid"].map(String::from)
        )
    );
    assert!(capabilities(&BTreeSet::from(["http".into()]), &Images::new()).is_empty());
    let services = Images::from([("tray".into(), worker(Program::Service("tray".into())))]);
    let caps = capabilities(&BTreeSet::new(), &services);
    assert_eq!(
        caps,
        BTreeSet::from(["tray", "desktop", "uuid", "base64"].map(String::from))
    );
}

#[test]
fn runtime_compiler_does_not_change_development_files_imports_or_plugin_grants() -> Result<()> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/workbench");
    let project = Project::read(&dir, false)?;
    let original = project.clone();
    let plan = Plan::new(&project, Mode::Auto)?;
    assert_eq!(project, original);
    assert_eq!(plan.plugins.len(), 2);
    assert_eq!(project.plugins.modules().len(), 3);
    let shared = plan.plugins["statistics"].bundle.files();
    assert!(shared.contains_key("src/summary.luau") && shared.contains_key("src/reading.luau"));
    assert_eq!(plan.profile(), "core");
    assert!(plan.warnings().is_empty());
    let full = Plan::new(&project, Mode::None)?;
    assert_eq!(full.profile(), "base");
    assert_eq!(full.app.bundle, project.app);
    Ok(())
}

#[test]
fn first_click_can_import_code_that_did_not_run_in_the_initial_frame() -> Result<()> {
    use louvre_ui::headless::Headless;
    let source = bundle(&[
        (
            "src/main.luau",
            r#"
            local ui = require("ui")
            local state = ui.state("waiting")
            return ui.Column{
                ui.Text{id="out", text=ui.binding(function() return state:get() end)},
                ui.Button{"Load", id="load", onClick=function()
                    state:set(require("./lazy").nextLabel())
                end}
            }"#,
        ),
        (
            "src/lazy.luau",
            r#"
            local count=0
            local function nextLabel()
                count+=1
                return require("./message").prefix..tostring(count)
            end
            return {nextLabel=nextLabel,unused=function() return require("./dead") end}"#,
        ),
        ("src/message.luau", "return {prefix='loaded '}"),
        ("src/dead.luau", "error('wrong module')"),
    ]);
    for enabled in [false, true] {
        let result = graph::reduce(
            &source,
            &BTreeSet::from([source.entry().into()]),
            enabled,
            &Images::new(),
        )?;
        assert_eq!(result.fallback, None);
        assert_eq!(
            result.bundle.files().contains_key("src/dead.luau"),
            !enabled
        );
        let packed =
            Bundle::from_trusted_bytecode(source.entry().into(), result.bundle.compile_native()?)?;
        let mut rt = Host::new().load_bundle(packed)?;
        let mut surface = Headless::default();
        rt.render(&mut surface);
        assert_eq!(rt.frame().find("out").unwrap().text, "waiting");
        for label in ["loaded 1", "loaded 2"] {
            let b = surface.bounds("load").unwrap();
            assert!(surface.click(&mut rt, b.x + 3., b.y + 3.)?);
            assert_eq!(rt.frame().find("out").unwrap().text, label);
        }
        rt.unmount()?;
    }
    Ok(())
}

#[test]
fn immutable_paths_reexports_and_protected_imports_retain_only_called_fields() {
    for load in [
        "local m = (require)(path)",
        "local fetch = require;local m = fetch(path)",
        "local fetch = (require); local nextFetch = fetch;local m = nextFetch(path)",
        "local fetch = require; local ok,m = pcall(fetch,path);assert(ok)",
        "local ok,m = pcall(require,path);assert(ok)",
        "local m = require('./' .. ('in' .. 'dex'))",
        "local m = require(((path)::string))",
    ] {
        let main = format!(
            r#"
            local prefix, part: string="./", "index"
            local path: string=prefix..part
            {load}
            local key="o".."k"
            assert(m[key]()==42)
            return require("ui").Text{{"42"}}"#
        );
        let r = reduce(&[
            ("src/main.luau", &main),
            ("src/index.luau", "return require('./inner')"),
            (
                "src/inner.luau",
                "return {ok=function() return 42 end, gone=function() return require('./unused') end}",
            ),
            ("src/unused.luau", "error('must not run')"),
        ]);
        works(&r);
        assert_eq!(r.bundle.files().len(), 3, "{load}");
        assert_eq!(r.functions["src/inner.luau"], ["export gone"]);
    }
}

#[test]
fn finite_branches_include_unexecuted_options_and_cap_cartesian_products() {
    for (expression, expected) in [
        ("if flag then 'a' elseif other then 'b' else 'c'", 3),
        ("flag and 'a' or 'b'", 2),
    ] {
        let main = format!(
            r#"local flag = true
            local path = "./" .. ({expression})
            assert(require(path).x()==1)
            return require("ui").Text{{"ok"}}"#
        );
        let r = reduce(&[
            ("src/main.luau", &main),
            ("src/a.luau", "return {x=function() return 1 end}"),
            ("src/b.luau", "return {x=function() return 2 end}"),
            ("src/c.luau", "return {x=function() return 3 end}"),
            ("src/d.luau", "error('not selected')"),
        ]);
        works(&r);
        assert_eq!(r.bundle.files().len(), expected + 1);
        assert!(r.bundle.files().contains_key("src/b.luau"));
    }
    let r = reduce(&[(
        "src/main.luau",
        "local x=if flag then 'a' else 'b';return require(x..x..x..x..x..x)",
    )]);
    assert!(r.fallback.unwrap().contains("dynamic require"));
}

#[test]
fn mutable_shadowed_and_out_of_scope_paths_stay_dynamic() {
    for expr in [
        "local r=require; r=another;return r('./a')",
        "local r=require; do local r=other; r('./c') end; return r('./a')",
        "local r=require;return proxy(r, './a')",
        "do local r=require end;return r('./a')",
        "local r=require;return function() return r end",
        "local p='./a'; p='./b';return require(p)",
        "local p='./';p ..= 'a'; return require(p)",
        "local p='./a'; local function edit() p='./b' end; edit();return require(p)",
        "local p='./a';local function load(p: string) return require(p) end;return load('./b')",
        "local p='./a';do local p='./b';return require(p) end",
        "local p='./a';for p in next,inputs do require(p) end",
        "local p='./a';for p=1,2 do require(p) end",
        "local p='./a'; function p() end; return require(p)",
        "do local p='./a' end;return require(p)",
        "local function get() return require(p) end;local p='./a';return get()",
        "local self='./a';function M:run() return require(self) end",
        "local p=if flag then './a' else nextModule() ;return require(p)",
        "local p=flag and './a';return require(p)",
    ] {
        let r = reduce(&[
            ("src/main.luau", expr),
            ("src/a.luau", "return 1"),
            ("src/b.luau", "return 2"),
        ]);
        assert!(r.fallback.is_some(), "{expr}");
        assert_eq!(r.bundle.files().len(), 3);
    }
}

#[test]
fn explicit_dynamic_imports_are_validated_and_apply_only_to_the_named_source() {
    let main = "local p=string.lower('./A');assert(require(p)==1);return require('ui').Text{'ok'}";
    let app = bundle(&[
        ("src/main.luau", main),
        ("src/a.luau", "return 1"),
        ("src/b.luau", "return 2"),
        ("src/c.luau", "return 3"),
    ]);
    let roots = BTreeSet::from(["src/main.luau".into()]);
    let analyze = |origin: &str, names: &[&str]| {
        graph::reduce_app(
            &app,
            &roots,
            true,
            &Images::new(),
            &BTreeMap::from([(
                origin.to_string(),
                names.iter().map(|s| String::from(*s)).collect(),
            )]),
        )
    };
    let r = analyze("src/main.luau", &["./a", "./b"]).unwrap();
    works(&r);
    assert_eq!(r.edges.iter().filter(|e| e.kind == "declared").count(), 2);
    assert_eq!(r.bundle.files().len(), 3);
    assert!(analyze("src/b.luau", &["./a"]).unwrap().fallback.is_some());
    for invalid in [&[][..], &["./bad"], &["../outside"], &["./a", "./a"]] {
        assert!(analyze("src/main.luau", invalid).is_err());
    }
    assert!(analyze("src/absent.luau", &["./a"]).is_err());
}

#[test]
fn constant_secondary_window_and_conditional_exports_are_reachable() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"local dir="src/"
        local w = require("window")
        w.open(dir.."other.luau")
        return require("./wrapper").x()"#,
        ),
        ("src/other.luau", "return 12"),
        (
            "src/wrapper.luau",
            "return require(if flag then './a' else './b')",
        ),
        (
            "src/a.luau",
            "return {x=function() return 1 end,y=function() return require('./d') end}",
        ),
        (
            "src/b.luau",
            "return {x=function() return 2 end,y=function() return require('./d') end}",
        ),
        ("src/d.luau", "return 4"),
    ]);
    assert_eq!(r.fallback, None);
    assert_eq!(r.bundle.files().len(), 5);
    assert!(r.bundle.files().contains_key("src/other.luau"));
    assert!(!r.bundle.files().contains_key("src/d.luau"));
}

#[test]
fn remove_unused_scalar_exports_but_keep_side_effects_and_interpolation() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"assert(require('./m').read()==2);return require('ui').Text{'ok'}"#,
        ),
        (
            "src/m.luau",
            r#"local count=0
            local hidden="LARGE_CONSTANT_THAT_SHOULD_DISAPPEAR"
            local function step() count+=1;return count end
            return {read=function() return count end, other=hidden, unused=99, disabled=false,
                    msg=`called {step()}`, result=step()}"#,
        ),
    ]);
    works(&r);
    let body = &r.bundle.files()["src/m.luau"];
    assert!(body.contains("result=step()") && body.contains("called {step()}"));
    assert!(!body.contains("LARGE_CONSTANT") && !body.contains("disabled=false"));
    assert_eq!(r.constants["src/m.luau"].len(), 3);
}

#[test]
fn gpui_renderers_follow_window_roots_and_pruned_module_members() {
    let r = reduce(&[
        (
            "src/main.luau",
            r#"local ui = require("ui")
            local w = require("@sdk/window")
            local prepare = function() w.open("src/" .. "secondary.luau") end
            local icon=require("./icons").icon
            return ui.Button{text="go",onClick=prepare}"#,
        ),
        (
            "src/secondary.luau",
            "local ui=require('ui'); return ui['Virtual'..'List']{}",
        ),
        (
            "src/icons.luau",
            "local u=require('@sdk/ui');return {icon=function() return u.Image{} end, unused=function() return u.Canvas{} end}",
        ),
        ("src/orphan.luau", "return require('ui').Canvas{}"),
    ]);
    assert_eq!(r.fallback, None);
    assert_eq!(r.renderers, BTreeSet::from(["grid", "image"]));
    let r = reduce(&[(
        "src/main.luau",
        "local u=require('@sdk/ui');return u.Canvas{u.Rect{}}",
    )]);
    assert_eq!(r.renderers, BTreeSet::from(["canvas"]));
    let r = reduce(&[("src/main.luau", "local u=require('ui');return u.Text{'ok'}")]);
    assert!(r.renderers.is_empty());
}

#[test]
fn unknown_ui_constructors_and_raw_node_mutation_keep_all_renderers() {
    for user in [
        "return ui[widget]{}",
        "local controls=ui;return controls.Image{}",
        "return {kind=name,src='logo.png'}",
        "return {[key]=name}",
        "local node=ui.Text{};node[k]=v;return node",
        "local node=ui.Text{};rawset(node,k,v);return node",
        "return require(module)",
        "return require('./external').render(ui)",
    ] {
        let main = format!("local ui=require('ui'); {user}");
        let r = reduce(&[("src/main.luau", &main)]);
        assert_eq!(
            r.renderers,
            caps::RENDERERS.iter().copied().collect(),
            "{user}"
        );
    }
}

#[test]
fn renderers_are_selected_for_custom_runners_only_and_explicit_hints_only_add() -> Result<()> {
    let root = tempfile::tempdir()?;
    let entry = root.path().join("main.luau");
    std::fs::write(&entry, "return require('ui').Table{}")?;
    let mut project = Project::read(&entry, false)?;
    let full: BTreeSet<_> = caps::RENDERERS.iter().copied().collect();
    for mode in [Mode::Auto, Mode::None] {
        assert_eq!(Plan::new(&project, mode)?.renderers, full);
    }
    for mode in [Mode::Size, Mode::Speed] {
        assert_eq!(
            Plan::new(&project, mode)?.renderers,
            BTreeSet::from(["grid"])
        );
    }
    project.package.assets.push("logo.svg".into());
    assert_eq!(
        Plan::new(&project, Mode::Size)?.renderers,
        BTreeSet::from(["grid", "image"])
    );
    project.package.keep_renderers.push("canvas".into());
    assert_eq!(Plan::new(&project, Mode::Size)?.renderers, full);
    project.package.keep_renderers.push("unknown".into());
    assert!(Plan::new(&project, Mode::Size).is_err());
    Ok(())
}
