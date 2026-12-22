use louvre_ui::{Error, Event, Host, Result, Runtime};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn drain(rt: &mut Runtime) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(4);
    while rt.pending_tasks() != 0 || rt.resources().timers != 0 {
        rt.poll()?;
        assert!(Instant::now() < deadline, "pending {:?}", rt.resources());
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

#[test]
fn only_two_new_globals_and_real_host_jobs_resume_in_sequence() -> Result<()> {
    let mut host = Host::new();
    host.register_task("twice", |n: u32, _| Ok(n * 2))?;
    host.register_task("fail", |_: (), _| {
        Err::<(), _>(Error::new("expected rejection"))
    })?;
    let mut app = host.load(
        r#"
        local ui,state,task=require("ui"),require("state"),require("@sdk/task")
        assert(require("host") == require("@sdk/host"))
        assert(require("state")==require("@sdk/state") and state.new==ui.state)
        assert(require("task")==task and runtime==nil and coroutine==nil and timer==nil)
        assert(type(async)=="function" and type(await)=="function" and ui.async==nil)
        assert(not pcall(function() task.overwrite=true end))
        local value=state.new("waiting")
        async(function()
            local a=await(task.run("twice",10))
            local b=await(task.run("twice",a))
            local got,err=pcall(function() await(task.run("fail")) end)
            assert(not got and string.find(tostring(err),"expected rejection"))
            local c=await(task.run("twice",1))
            local result=async(function(x,y) return x+y,nil,23 end,b,c)
            local sum,nothing,z=await(result)
            assert(nothing==nil and z==23)
            assert(not pcall(function() await(task.run("no.grant")) end))
            value:set(tostring(sum))
        end)
        return ui.Text{text=value}
    "#,
    )?;
    assert_eq!(app.frame().root.text, "waiting");
    drain(&mut app)?;
    assert_eq!(app.frame().root.text, "42");
    Ok(())
}

#[test]
fn all_race_timeout_and_cancel_have_stable_results() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,t=require("ui"),require("task")
        local state=require("state").new("start")
        async(function()
            local result=await(t.all({
                async(function() await(t.sleep(15)); return "a" end),
                async(function() return "b" end),
                async(function() return nil end),
            }))
            assert(result.n==3 and result[1]=="a" and result[2]=="b" and not result[3])
            local slow=t.sleep(60000)
            local winner=await(t.race({slow,async(function() return "first" end)}))
            assert(winner=="first" and t.status(slow)=="cancelled")
            local ok,err = pcall(function() return await(t.timeout(t.sleep(60000),5)) end)
            assert(not ok and tostring(err):find("timed out"))
            assert(await(t.timeout(async(function() return 7 end),60000))==7)
            local cancelled=t.sleep(60000)
            local waiter=async(function() return pcall(function() await(cancelled) end) end)
            t.cancel(cancelled)
            assert(not await(waiter))
            local s=t.scope()
            local a=s:run(function() await(t.sleep(60000)); error("escaped") end)
            s:cancel()
            assert(t.status(a)=="cancelled")
            state:set("complete")
        end)
        return ui.Text{text=state}
    "#,
    )?;
    drain(&mut app)?;
    assert_eq!(app.frame().root.text, "complete");
    Ok(())
}
#[test]
fn tracked_effects_watchers_and_events_follow_the_component_scope() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,state,event=require("ui"),require("state"),require("event")
        local n,show=state.new(1),state.new(true)
        local total,watch,once=state.new(0),state.new(0),state.new(0)
        local unit=ui.component{key="unit",
            onMount=function()
                state.effect(function() total:set(2*n:get()) end)
                state.watch(n,function(next,old) watch:set(watch:get()+next-old) end)
                event.on("add",function(k) n:set(n:get()+k) end)
                event.once("add",function(k) once:set(k) end)
            end,
            render=function() return ui.Text{"unit"} end
        }
        return ui.Column{
            ui.binding(function() if show:get() then return unit end; return ui.Text{"removed"} end),
            ui.Text{id="sum",text=ui.binding(function() return total:get().."/"..watch:get().."/"..once:get() end)},
            ui.Button{id="more",onClick=function() event.emit("add",2); event.emit("add",3) end},
            ui.Button{id="bad",onClick=function() event.emit("add",12); error("abort") end},
            ui.Button{id="hide",onClick=function() show:set(false) end},
            ui.Button{id="reset",onClick=function() n:set(12); assert(event.emit("add",1)==0) end}}
    "#,
    )?;
    assert_eq!(app.frame().find("sum").unwrap().text, "2/0/0");
    assert!(app.dispatch("bad", Event::Press).is_err());
    app.dispatch("more", Event::Press)?;
    assert_eq!(app.frame().find("sum").unwrap().text, "12/5/2");
    app.dispatch("hide", Event::Press)?;
    app.dispatch("reset", Event::Press)?;
    assert_eq!(app.frame().find("sum").unwrap().text, "12/5/2");
    Ok(())
}

#[test]
fn timers_stop_with_owner_and_failed_events_do_not_cancel_existing_tasks() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,task,timer=require("ui"),require("task"),require("timer")
        local h,result=nil,ui.state("idle")
        local debounce=timer.debounce(10,function(s) result:set(s) end)
        return ui.Column {
            ui.Text{id="out",text=result},
            ui.Button{id="start",onClick=function()
                local count=0
                h=timer.interval(4,function()
                    count+=1
                    if count==2 then
                        timer.cancel(h)
                        debounce("stale"); debounce("fresh")
                    end
                end)
            end},
            ui.Button{id="fail",onClick=function() task.cancel(h); error("abort") end}}
    "#,
    )?;
    app.dispatch("start", Event::Press)?;
    assert!(app.dispatch("fail", Event::Press).is_err());
    drain(&mut app)?;
    assert_eq!(app.frame().find("out").unwrap().text, "fresh");
    Ok(())
}
#[test]
fn a_real_pending_rust_job_and_late_wakeup_cannot_outlive_owner() -> Result<()> {
    let mut host = Host::new();
    let started = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));
    let (in_job, stopping) = (started.clone(), stopped.clone());
    host.register_task("slow", move |_: (), token| {
        in_job.store(true, Ordering::Release);
        let end = Instant::now() + Duration::from_secs(3);
        while !token.is_cancelled() && Instant::now() < end {
            thread::yield_now()
        }
        stopping.store(token.is_cancelled(), Ordering::Release);
        Ok(13)
    })?;
    let mut app=host.load(r#"
        local ui,t=require("ui"),require("task")
        local show=ui.state(true)
        local el=ui.component{key="pending",onMount=function()
            async(function() await(t.run("slow")); error("stale") end)
            async(function() await(t.sleep(60000)); error("retired") end)
        end,render=function() return ui.Button{"hide",id="hide",onClick=function() show:set(false) end} end}
        return ui.Column{ui.binding(function() if show:get() then return el end; return ui.Text{"gone"} end)}
    "#)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while !started.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(app.reload("error('bad edit')").is_err());
    app.dispatch("hide", Event::Press)?;
    while !stopped.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert_eq!(app.resources(), Default::default());
    app.poll()?;
    app.unmount()
}
#[test]
fn unhandled_rejection_is_a_transaction_error_and_await_requires_async() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,t=require("ui"),require("task")
        local s=ui.state("start")
        return ui.Column{
            ui.Text{id="s",text=s},
            ui.Button{id="fail",onClick=function()
                async(function() s:set("changed"); error("task rejected") end)
            end},
            ui.Button{id="bad",onClick=function() await(t.sleep(10000)) end},
            ui.Button{id="later",onClick=function()
                async(function() await(t.nextTick()); s:set("changed"); error("late rejection") end)
            end},
        }
    "#,
    )?;
    assert!(
        app.dispatch("fail", Event::Press)
            .unwrap_err()
            .to_string()
            .contains("task rejected")
    );
    assert!(
        app.dispatch("bad", Event::Press)
            .unwrap_err()
            .to_string()
            .contains("inside async")
    );
    assert_eq!(app.resources(), Default::default());
    app.dispatch("later", Event::Press)?;
    assert!(
        drain(&mut app)
            .unwrap_err()
            .to_string()
            .contains("late rejection")
    );
    assert_eq!(app.frame().find("s").unwrap().text, "start");
    Ok(())
}

#[test]
fn deferred_requests_do_not_block_workers_and_cancel_on_teardown() -> Result<()> {
    use std::{cell::RefCell, rc::Rc};
    let replies = Rc::new(RefCell::new(Vec::new()));
    let stash = replies.clone();
    let mut host = Host::new();
    host.register_deferred("io", move |_: (), token, done| {
        stash.borrow_mut().push((token, done))
    })?;
    host.register_task("compute", |_: (), _| Ok("ready"))?;
    host.register_deferred("drop", |_: (), _, _| {})?;
    let mut app = host.load(
        r#"
        local t,ui=require("task"),require("ui")
        local requests={}
        for i=1,8 do requests[i]=t.run("io") end
        local text=ui.state("busy")
        async(function()
            local ok,err=pcall(function() await(t.run("drop")) end)
            assert(not ok and string.find(tostring(err),"dropped"))
            text:set(await(t.run("compute")))
        end)
        return ui.Column{
            ui.Text{id="text",text=text},
            ui.Button{id="cancel",onClick=function() t.cancel(requests[1]) end},
        }
    "#,
    )?;
    assert_eq!(replies.borrow().len(), 8);
    let end = Instant::now() + Duration::from_secs(4);
    while app.frame().find("text").unwrap().text != "ready" {
        app.poll()?;
        assert!(Instant::now() < end);
        thread::yield_now()
    }
    app.dispatch("cancel", Event::Press)?;
    assert!(replies.borrow()[0].0.is_cancelled());
    assert!(!replies.borrow()[1].0.is_cancelled());
    drop(app);
    assert!(
        replies
            .borrow()
            .iter()
            .all(|(token, _)| token.is_cancelled())
    );
    Ok(())
}

#[test]
fn effect_cleanup_is_scoped_and_transactional_and_does_not_collect_new_reads() -> Result<()> {
    use std::{cell::RefCell, rc::Rc};
    let log = Rc::new(RefCell::new(Vec::new()));
    let events = log.clone();
    let mut host = Host::new();
    host.register_action("log", move |s: String| {
        let push = events.clone();
        Ok(move || push.borrow_mut().push(s))
    })?;
    let mut app = host.load(
        r#"
        local ui,s,t,h=require("ui"),require("state"),require("task"),require("host")
        local show,n,extra=s.new(true),s.new(1),s.new(0)
        local function record(message) h.action("log",message) end
        local reads=0
        s.watch(function() reads+=1; return n:get() end,function() end)
        local stop=s.effect(function()
            local v=n:get()
            s.untrack(function() extra:get() end)
            record("start "..v)
            return function() record("end "..v.." "..extra:get()) end
        end)
        local child=ui.component{key="worker",
            onMount=function()
                s.effect(function()
                    return function() record("child cleanup"); extra:set(42) end
                end)
                async(function()
                    t.onCancel(function() record("child cancellation") end)
                    await(t.sleep(60000))
                end)
            end,
            render=function() return ui.Text{"child"} end}
        return ui.Column{
            ui.binding(function() return if show:get() then child else ui.Text{"gone"} end),
            ui.Text{id="extra",text=ui.binding(function() return tostring(extra:get()) end)},
            ui.Button{id="ignore",onClick=function()
                assert(reads==1,"watch did not cache initial read")
                extra:set(10)
            end},
            ui.Button{id="next",onClick=function() n:set(n:get()+1) end},
            ui.Button{id="hide",onClick=function() show:set(false) end},
            ui.Button{id="bad",onClick=function() stop();error("abort stop") end},
            ui.Button{id="stop",onClick=function() stop(); stop() end},
        }
    "#,
    )?;
    assert_eq!(&*log.borrow(), &["start 1"]);
    app.dispatch("ignore", Event::Press)?;
    assert!(app.dispatch("bad", Event::Press).is_err());
    app.dispatch("next", Event::Press)?;
    assert_eq!(&*log.borrow(), &["start 1", "end 1 10", "start 2"]);
    app.dispatch("hide", Event::Press)?;
    assert_eq!(app.frame().find("extra").unwrap().text, "42");
    assert_eq!(app.resources().timers, 0);
    let mut last = log.borrow()[3..].to_vec();
    last.sort();
    assert_eq!(last, ["child cancellation", "child cleanup"]);
    app.dispatch("stop", Event::Press)?;
    app.dispatch("next", Event::Press)?;
    app.unmount()?;
    assert_eq!(log.borrow().len(), 6);
    assert_eq!(log.borrow()[5], "end 2 42");
    let app = host.load(
        r#"
        require("state").effect(function()
            return function() require("host").action("log","shutdown") end
        end)
        return require("ui").Text{"root"}"#,
    )?;
    app.unmount()?;
    assert_eq!(log.borrow()[6], "shutdown");
    Ok(())
}

#[test]
fn wrap_supports_methods_nil_arguments_and_clean_failure_of_parent() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,t,host=require("ui"),require("task"),require("host")
        local state=require("state").new("waiting")
        local function legacy(key,a,b,done)
            assert(b==nil)
            host.after(key,2,function() done(a,nil) end)
        end
        local function method(self,key,err,done)
            assert(type(key)=="string")
            done(self.value,err)
        end
        async(function()
            local lookup=t.wrap(method,{value=42})
            assert(await(t.wrap(legacy)("ok",nil))=="ok")
            assert(await(lookup(nil))==42)
            local ok,why=pcall(function() await(lookup("rejected")) end)
            assert(not ok and why=="rejected")
            local sleeper
            local parent=async(function()
                sleeper=t.sleep(60000)
                error("stop child")
            end)
            assert(not pcall(await,parent) and t.status(sleeper)=="cancelled")
            state:set("complete")
        end)
        return ui.Text{text=state}
    "#,
    )?;
    drain(&mut app)?;
    assert_eq!(app.frame().root.text, "complete");
    Ok(())
}

#[test]
fn debounce_and_throttle_restore_their_previous_window_on_rollback() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,timer=require("ui"),require("timer")
        local value=ui.state("idle")
        local debounce=timer.debounce(60000,function() error("obsolete work") end)
        local throttle=timer.throttle(60000,function() value:set("accepted") end)
        return ui.Column{
            ui.Text{id="value",text=value},
            ui.Button{id="start",onClick=debounce},
            ui.Button{id="fail",onClick=function()
                assert(throttle())
                debounce()
                error("rollback")
            end},
            ui.Button{id="retry",onClick=function()
                assert(throttle() and not throttle())
                for i=1,50 do debounce() end
                timer.cancel(debounce())
            end}}
    "#,
    )?;
    app.dispatch("start", Event::Press)?;
    assert!(app.dispatch("fail", Event::Press).is_err());
    assert_eq!(app.resources().timers, 1);
    assert_eq!(app.frame().find("value").unwrap().text, "idle");
    app.dispatch("retry", Event::Press)?;
    assert_eq!(app.resources(), Default::default());
    assert_eq!(app.frame().find("value").unwrap().text, "accepted");
    Ok(())
}

#[test]
fn cancelling_a_scope_resumes_an_independent_waiter_only_after_commit() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui,t=require("ui"),require("task")
        local group=t.scope()
        local state=ui.state("busy")
        local child=group:run(function() await(t.sleep(60000)) end)
        async(function()
            local ok,err=pcall(await, child)
            assert(not ok and err=="cancelled")
            state:set("cancelled")
        end)
        return ui.Column{
            ui.Text{id="value",text=state},
            ui.Button{id="fail",onClick=function() group:cancel(); error("rollback") end},
            ui.Button{id="stop",onClick=function()
                assert(t.status(child)=="pending")
                group:cancel()
                group:cancel()
                assert(t.status(child)=="cancelled" and state:get()=="busy")
            end}}
    "#,
    )?;
    assert!(app.dispatch("fail", Event::Press).is_err());
    assert_eq!(app.resources().timers, 1);
    app.dispatch("stop", Event::Press)?;
    assert_eq!(app.resources().timers, 1);
    drain(&mut app)?;
    assert_eq!(app.frame().find("value").unwrap().text, "cancelled");
    assert_eq!(app.resources(), Default::default());
    Ok(())
}
