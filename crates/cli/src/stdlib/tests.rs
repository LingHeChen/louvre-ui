use super::*;
use crate::{Project, manifest};
use louvre_ui::{Event, Runtime};
use std::{
    fs,
    time::{Duration, Instant},
};

fn app(script: &str, opts: &Settings) -> Result<Runtime> {
    Ok(configure(Project::host()?, opts, &Pool::default())?.load(script)?)
}
pub(super) fn drain(app: &mut Runtime) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(5);
    while app.pending_tasks() > 0 || app.resources().timers > 0 {
        app.poll()?;
        assert!(Instant::now() < end, "pending {:?}", app.resources());
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

#[test]
fn environment_is_scoped_and_production_only_embeds_explicit_public_values() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = tmp.path();
    fs::write(
        p.join("louvre.toml"),
        r#"
[package]
name="LOUVRE"
[env]
public=["API_URL"]
allow=["PATH"]
[env.defaults]
PORT="3000"
"#,
    )?;
    fs::write(
        p.join(".env"),
        "API_URL=dev\nTOKEN=do-not-ship\nG=α#β # not in value\n",
    )?;
    fs::write(p.join(".env.local"), "API_URL=local\nLOCAL=secret\n")?;
    fs::write(p.join(".env.development"), "export API_URL='development'\n")?;
    fs::write(
        p.join(".env.development.local"),
        "API_URL=\"local#dev\" # dev\n",
    )?;
    fs::write(
        p.join(".env.production"),
        "API_URL=https://api.example.com\n",
    )?;
    let config = manifest::load(p)?;
    let dev = Settings::read(p, Some(&config), false)?;
    assert_eq!(dev.values["API_URL"], "local#dev");
    assert_eq!(dev.values["G"], "α#β");
    assert_eq!(
        dev.environment(true)["values"]["PATH"],
        std::env::var("PATH")?
    );
    assert!(dev.environment(true)["values"].get("HOME").is_none());
    let prod = Settings::read(p, Some(&config), true)?;
    let text = serde_json::to_string(&prod)?;
    assert_eq!(prod.values.len(), 1);
    assert_eq!(prod.values["API_URL"], "https://api.example.com");
    assert!(
        !text.contains("secret") && !text.contains("do-not-ship") && !text.contains("local#dev")
    );
    let mut runtime = app(
        r#"local env=require("env")
        assert(env.isDev and env.isPreview and not env.isPackaged and env.get("PATH")==nil)
        assert(not env.has("SHELL") and env.get("MISSING","default")=="default")
        assert(require("app").name=="LOUVRE")
        return require("ui").Text{env.get("API_URL")}"#,
        &dev,
    )?;
    assert_eq!(runtime.frame().root.text, "local#dev");
    let replacement = configure(Project::host()?, &prod, &Pool::default())?;
    runtime.reconfigure(
        replacement,
        louvre_ui::Bundle::single(
            r#"local env=require("env")
        assert(env.isPackaged and env.mode=="production" and env.get("TOKEN")==nil)
        return require("ui").Text{env.get("API_URL")}"#,
        )?,
        vec![],
    )?;
    assert_eq!(runtime.frame().root.text, "https://api.example.com");
    fs::write(p.join(".env"), "NOT_A_KEY missing equals secret")?;
    let e = Settings::read(p, Some(&config), false)
        .unwrap_err()
        .to_string();
    assert!(e.contains(".env:1") && !e.contains("secret"));
    Ok(())
}

#[test]
fn data_and_path_libraries_match_the_luau_api() -> Result<()> {
    let mut rt = app(
        r#"
    local ui=require("ui")
    local i=require("i18n")
    local path,dirs=require("path"),require("dirs")
    assert(path.isAbsolute(dirs.appData()) and path.isAbsolute(dirs.cache()))
    assert(path.basename(path.join("a","中文.toml"))=="中文.toml")
    assert(path.extname("note.md")==".md" and path.normalize("a/../b")=="b")
    local t=require("@sdk/time")
    assert(t.parse(t.iso(1000))==1000 and t.format(0,"%Y",true)=="1970")
    assert(t.now()>0 and t.monotonic()>=0)
    assert(not pcall(t.format,0,"%Q",true))
    local b=require("base64")
    assert(b.decode(b.encode("\000\255花"))=="\000\255花")
    local url=require("url")
    assert(url.decode(url.encode("hello #风景"))=="hello #风景")
    assert(url.join("https://example.org/a","/b")=="https://example.org/b")
    local parsed=url.parse("https://example.org/abc?"..url.params({q="雨 天",limit=3}))
    assert(parsed.params.q=="雨 天" and parsed.host=="example.org")
    local minimal=url.parse("file:///a/b")
    assert(minimal.port==nil and minimal.host==nil and minimal.fragment==nil and minimal.query==nil,
        "absent URL fields must be nil")
    local toml=require("toml")
    assert(toml.parse(toml.stringify({name="春天",data={code=23}})).data.code==23)
    local uuid=require("uuid")
    assert(#uuid.v4()==36 and uuid.v4()~=uuid.v4())
    local c=require("collection")
    assert(c.reduce(c.unique({1,2,1}),function(a,b) return a+b end,0)==3)
    assert(c.groupBy({1,2,3},function(v) return v%2 end)[1][2]==3)
    local sys=require("system").info()
    assert(sys.totalMemory>0 and sys.cpuCount>=1)
    i.add("zh",{hello="你好，{name}"})
    i.add("en",{hello="Welcome, {name}"})
    i.setLocale("zh-CN")
    return ui.Column{
        ui.Text{id="title",text=ui.binding(function()return i.t("hello",{name="Louvre"}) end)},
        ui.Button{id="lang",onClick=function()
            require("log").info("switch locale")
            i.setLocale("en")
        end}
    }"#,
        &Settings::default(),
    )?;
    assert_eq!(rt.frame().find("title").unwrap().text, "你好，Louvre");
    rt.dispatch("lang", Event::Press)?;
    assert_eq!(rt.frame().find("title").unwrap().text, "Welcome, Louvre");
    Ok(())
}

#[test]
fn async_files_roundtrip_binary_watch_and_store() -> Result<()> {
    let mut rt = app(
        r#"
        local ui,t=require("ui"),require("task")
        local text=ui.state("pending")
        local fs,store=require("fs"),require("store")
        async(function()
            local name="测试/a.txt"
            await(fs.mkdir("测试"))
            assert(not await(fs.exists(name)))
            local raw="hello \255\000中文"
            assert(await(fs.write(name,raw))==#raw)
            assert(await(fs.read(name))==raw and await(fs.list("测试"))[1]=="a.txt")
            local changed=false
            local watch=fs.watch(name,function(what,info) changed=what=="changed" and info.size==4 end,25)
            await(t.sleep(25))
            await(fs.write(name,"test"))
            for _=1,50 do if changed then break end; await(t.sleep(10)) end
            t.cancel(watch)
            assert(changed)
            await(fs.rename(name,"测试/b.txt"))
            assert(await(fs.remove("测试/b.txt")))
            assert(not pcall(function() await(fs.read("../secret")) end))
            assert(not pcall(function() await(fs.read("/unexpected")) end))
            assert(await(store.get("missing",false))==false)
            await(store.set("order",{amount=412}))
            assert(await(store.get("order")).amount==412)
            assert(await(store.delete("order")))
            assert(not pcall(function()await(require("process").exec("unlisted")) end))
            text:set("ok")
        end)
        return ui.Text{text=text}
    "#,
        &Settings::default(),
    )?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().root.text, "ok");
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_cannot_escape_the_directory_handle() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let storage = files::Storage::new(&Settings::default(), None)?;
    std::os::unix::fs::symlink(temp.path(), storage.data.join("escape"))?;
    fs::write(temp.path().join("data"), b"preserved")?;
    assert!(storage.write("escape/data", b"no", || true).is_err());
    assert!(storage.read("escape/data").is_err());
    assert_eq!(fs::read(temp.path().join("data"))?, b"preserved");
    Ok(())
}

#[test]
fn explicit_process_grant_and_no_shell_interpolation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut host = Host::new();
    let mut settings = Settings::default();
    let program = std::env::current_exe()?.to_string_lossy().into_owned();
    settings.permissions.process.insert(program.clone());
    let storage = Arc::new(files::Storage::new(&settings, Some(temp.path()))?);
    process::install(&mut host, &settings, storage, true)?;
    host.register_library("process", include_str!("luau/process.luau"))?;
    host.register("test.self", move |_: ()| Ok(program.clone()))?;
    let mut rt=host.load(r#"
        local ui=require("ui")
        local text=ui.state("pending")
        async(function()
            local child=require("process").spawn(require("host").call("test.self"),{"--list"},10000)
            local result=await(child.wait())
            assert(result.success and result.code==0 and result.stdout:find("explicit_process_grant"))
            assert(child.status()=="fulfilled")
            text:set("done")
        end)
        return ui.Text{text=text}
    "#)?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().root.text, "done");
    Ok(())
}

#[test]
fn picking_a_file_does_not_grant_its_directory_or_write_access() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().canonicalize()?;
    let a = dir.join("picked.txt");
    let b = dir.join("other.txt");
    fs::write(&a, "one")?;
    fs::write(&b, "two")?;
    let storage = files::Storage::new(&Settings::default(), None)?;
    storage.grant(&a, false)?;
    let path = a.to_str().unwrap();
    assert_eq!(storage.read(path)?, b"one");
    assert_eq!(storage.shell_path(path)?, a);
    assert!(storage.write(path, b"denied", || true).is_err());
    assert!(storage.read(b.to_str().unwrap()).is_err());
    assert!(storage.shell_path(b.to_str().unwrap()).is_err());
    let dest = dir.join("saved.txt");
    storage.grant(&dest, true)?;
    storage.write(dest.to_str().unwrap(), b"ok", || true)?;
    assert_eq!(fs::read(dest)?, b"ok");
    storage.grant(&dir, false)?;
    assert_eq!(storage.read(b.to_str().unwrap())?, b"two");
    assert!(storage.write(b.to_str().unwrap(), b"no", || true).is_err());
    Ok(())
}

#[test]
fn async_example_debounces_cancels_and_restarts() -> Result<()> {
    let source = include_str!("../../../../examples/async.luau");
    let mut rt = app(source, &Settings::default())?;
    for _ in 0..3 {
        rt.dispatch("go", Event::Press)?;
    }
    // Only the final click may start a pair of reads.
    assert_eq!(rt.resources().timers, 1);
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.frame().find("go").unwrap().text != "取消" {
        rt.poll()?;
        assert!(Instant::now() < deadline, "timed out starting reads");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(rt.resources().timers, 2);
    rt.dispatch("go", Event::Press)?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().find("phase").unwrap().text, "已取消加载");
    assert_eq!(rt.frame().find("go").unwrap().text, "并行加载");
    rt.dispatch("go", Event::Press)?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().find("phase").unwrap().text, "订单、库存已就绪");
    assert_eq!(rt.resources().timers, 0);
    Ok(())
}

#[test]
fn failed_language_change_keeps_the_previous_fallback() -> Result<()> {
    let mut rt = app(
        r#"
        local ui,i=require("ui"),require("i18n")
        i.add("zh",{title="标题"})
        i.add("en",{title="Title"})
        i.setLocale("es-ES")
        return ui.Column{
            ui.Text{id="title",text=ui.binding(function()return i.t("title") end)},
            ui.Button{id="abort",onClick=function()
                i.setFallback("zh")
                error("abort")
            end},
            ui.Button{id="fr",onClick=function() i.setLocale("fr-FR") end},
            ui.Button{id="change",onClick=function() i.setFallback("zh") end}
        }"#,
        &Settings::default(),
    )?;
    assert_eq!(rt.frame().find("title").unwrap().text, "Title");
    assert!(rt.dispatch("abort", Event::Press).is_err());
    rt.dispatch("fr", Event::Press)?;
    assert_eq!(rt.frame().find("title").unwrap().text, "Title");
    rt.dispatch("change", Event::Press)?;
    assert_eq!(rt.frame().find("title").unwrap().text, "标题");
    Ok(())
}

#[test]
fn walking_to_a_path_root_stays_there() -> Result<()> {
    app(
        r#"
        local path=require("path")
        local root=if require("env").platform=="windows" then "C:\\" else "/"
        local dir=path.dirname(path.join(root,"文档"))
        assert(dir==root and path.dirname(dir)==root)
        assert(path.dirname("note.txt")==".")
        assert(path.normalize(path.join(root,"..",".."))==root)
        return require("ui").Text{"ok"}
        "#,
        &Settings::default(),
    )?;
    Ok(())
}
