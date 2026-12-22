use louvre_ui::{Error, Event, Host, Result, Runtime};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn drain(rt: &mut Runtime) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.pending_tasks() > 0 {
        rt.poll()?;
        assert!(Instant::now() < deadline, "worker never finished");
        std::thread::yield_now();
    }
    Ok(())
}

#[test]
fn superseding_work_cancels_an_inflight_job_and_only_the_new_result_commits() -> Result<()> {
    let mut host = Host::new();
    let (started, starting) = mpsc::channel();
    let (stopped, stopping) = mpsc::channel();
    let main = std::thread::current().id();
    host.register_task("lookup", move |n: i32, token| {
        assert_ne!(main, std::thread::current().id());
        if n == 1 {
            started.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            while !token.is_cancelled() && Instant::now() < deadline {
                std::thread::yield_now();
            }
            stopped.send(token.is_cancelled()).unwrap();
        }
        Ok(n * 10)
    })?;
    host.register(
        "owner",
        move |_: ()| Ok(main == std::thread::current().id()),
    )?;
    let mut rt = host.load(
        r#"
        local ui,host = require("ui"),require("host")
        local value = ui.state("pending")
        local function lookup(n)
            host.task("result","lookup",n,function(result,err)
                assert(not err and host.call("owner"))
                value:set(tostring(result))
            end)
        end
        return ui.component{key="unit",onMount=function() lookup(1) end,render=function()
            return ui.Button{id="go",text=value,onClick=function() lookup(2) end}
        end}
    "#,
    )?;
    starting.recv_timeout(Duration::from_secs(3)).unwrap();
    rt.dispatch("go", Event::Press)?;
    assert!(stopping.recv_timeout(Duration::from_secs(3)).unwrap());
    assert_eq!(rt.pending_tasks(), 1);
    drain(&mut rt)?;
    assert_eq!(rt.frame().root.text, "20");
    assert_eq!(rt.frame().revision, 3);
    Ok(())
}

#[test]
fn unmount_reload_and_drop_release_callbacks_and_signal_cancellation() -> Result<()> {
    let mut host = Host::new();
    let (started, starting) = mpsc::channel();
    let (done, receive) = mpsc::channel();
    host.register_task("wait", move |_: (), token| {
        started.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !token.is_cancelled() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        done.send(token.is_cancelled()).unwrap();
        Ok(123)
    })?;
    let src = r#"
        local ui,h=require("ui"),require("host")
        local show=ui.state(true)
        local panel=ui.component{key="p",onMount=function()
            h.task("task","wait",nil,function() error("stale result") end)
        end,render=function() return ui.Text{"mounted"} end}
        return ui.Row{ui.Button{id="toggle",onClick=function() show:set(not show:get()) end},
            ui.binding(function() return if show:get() then panel else ui.Text{"idle"} end)}
    "#;
    let timeout = Duration::from_secs(4);
    let mut rt = host.load(src)?;
    starting.recv_timeout(timeout).unwrap();
    rt.dispatch("toggle", Event::Press)?;
    assert_eq!(rt.pending_tasks(), 0);
    assert!(receive.recv_timeout(timeout).unwrap());
    rt.dispatch("toggle", Event::Press)?;
    starting.recv_timeout(timeout).unwrap();
    rt.reload(src)?;
    assert!(receive.recv_timeout(timeout).unwrap());
    starting.recv_timeout(timeout).unwrap();
    drop(rt);
    assert!(receive.recv_timeout(timeout).unwrap());
    Ok(())
}

#[test]
fn actions_and_work_rollback_together_and_cancel_before_launch() -> Result<()> {
    let mut host = Host::new();
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    host.register_task("bad", move |_: (), _| {
        flag.store(true, Ordering::Relaxed);
        Ok(())
    })?;
    let mut rt = host.load(
        r#"
        local ui,h=require("ui"),require("host")
        local function submit() h.task("unit","bad",nil,function() error("unexpected") end) end
        return ui.Row{
            ui.Button{id="fail",onClick=function() submit() error("stop") end},
            ui.Button{id="cancel",onClick=function() submit() h.cancel("unit") end},
            ui.Button{id="many",onClick=function()
                for i=1,65 do h.task(tostring(i),"bad",nil,function() end) end
            end}}
    "#,
    )?;
    assert!(rt.dispatch("fail", Event::Press).is_err());
    rt.dispatch("cancel", Event::Press)?;
    assert!(rt.dispatch("many", Event::Press).is_err());
    assert_eq!(rt.pending_tasks(), 0);
    assert!(!ran.load(Ordering::Relaxed));
    Ok(())
}

#[test]
fn error_delivery_chains_new_work_and_callback_failures_restore_the_frame() -> Result<()> {
    let mut host = Host::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    host.register_task("work", move |n: i32, _| {
        count.fetch_add(1, Ordering::Relaxed);
        if n == 0 {
            Err(Error::new("expected failure"))
        } else {
            Ok(n + 1)
        }
    })?;
    let mut rt = host.load(
        r#"
        local ui,h=require("ui"),require("host")
        local text=ui.state("pending")
        return ui.component{key="owner",onMount=function()
            h.task("a","work",0,function(value,err)
                assert(value==nil and err=="expected failure")
                h.task("b","work",1,function(n) text:set(tostring(n)) end)
            end)
        end,render=function()
            return ui.Button{id="fail",text=text,onClick=function()
                h.task("c","work",2,function() text:set("bad") error("callback rejected") end)
            end}
        end}
    "#,
    )?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().root.text, "2");
    rt.dispatch("fail", Event::Press)?;
    let err = drain(&mut rt).unwrap_err();
    assert!(err.to_string().contains("callback rejected"));
    assert_eq!(rt.frame().root.text, "2");
    assert_eq!(rt.pending_tasks(), 0);
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    Ok(())
}

#[test]
fn repeated_reload_cannot_exceed_worker_limit_or_run_superseded_queued_jobs() -> Result<()> {
    use std::sync::{Condvar, Mutex};
    let mut host = Host::new();
    let (tx, rx) = mpsc::channel();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_gate = gate.clone();
    host.register_task("gate", move |n: i32, token| {
        tx.send(n).unwrap();
        if n == 0 {
            let (lock, changed) = &*worker_gate;
            let result = changed
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(4), |open| !*open)
                .unwrap();
            assert!(!result.1.timed_out());
            assert!(token.is_cancelled());
        }
        Ok(n)
    })?;
    let src = r#"
        local ui,host=require("ui"),require("host")
        local generation=0
        local last=ui.state("wait")
        return ui.component{key="p",onMount=function()
            for i=1,if generation==0 then 4 else 1 do
                host.task(tostring(i),"gate",generation,function(n) last:set(tostring(n)) end)
            end
        end,render=function() return ui.Text{text=last} end}
    "#;
    let mut app = host.load(src)?;
    for _ in 0..4 {
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
    }
    for i in 1..=4 {
        app.reload(&src.replace("generation=0", &format!("generation={i}")))?;
        assert_eq!(app.pending_tasks(), 1);
    }
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(40)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    drain(&mut app)?;
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![4]);
    assert_eq!(app.frame().root.text, "4");
    Ok(())
}
