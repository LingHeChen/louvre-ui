use super::*;

#[cfg(louvre_workers)]
fn workers() -> Images {
    ["sqlite", "regex"]
        .into_iter()
        .map(|name| {
            let image = deps::bundled::package(name)
                .unwrap()
                .image(true)
                .unwrap()
                .unwrap();
            (name.to_owned(), image)
        })
        .collect()
}

#[cfg(louvre_workers)]
fn runtime(pool: &Pool, script: &str) -> louvre_ui::Result<louvre_ui::Runtime> {
    let (sqlite, regex) = (
        include_str!("../../../../extensions/sqlite/index.luau"),
        include_str!("../../../../extensions/regex/index.luau"),
    );
    let bundle = louvre_ui::Bundle::new(
        "main.luau",
        [
            ("main.luau".into(), script.into()),
            ("sqlite.luau".into(), sqlite.into()),
            ("regex.luau".into(), regex.into()),
        ],
    )?;
    let host = pool.bind(Host::new())?;
    pool.stage(&workers(), || host.load_bundle(bundle))
}

#[cfg(louvre_workers)]
#[test]
fn persistent_database_and_isolated_preview_have_separate_lifetimes() {
    let root = tempfile::tempdir().unwrap();
    let open = r#"local s=require("./sqlite")
        local db=s.open("orders.db")
        db:execute("CREATE TABLE IF NOT EXISTS sample(v TEXT)")
        local seen=#db:query("SELECT * FROM sample")
        db:execute("INSERT INTO sample VALUES (?)",{"茶,花"})
        assert(not pcall(db.execute, db, "ATTACH DATABASE ':memory:' AS other"))
        assert(not pcall(db.query, db, "DELETE FROM sample"))
        assert(not pcall(s.open, "../wrong.db"))
        assert(db:close())
        return require("ui").Text{id="n",text=tostring(seen)}"#;
    for n in ["0", "1"] {
        let pool = Pool {
            data: Some(root.path().to_path_buf()),
            ..Default::default()
        };
        let rt = runtime(&pool, open).unwrap();
        assert_eq!(rt.frame().find("n").unwrap().text, n);
        rt.unmount().unwrap();
    }
    let preview = runtime(&Pool::default(), open).unwrap();
    assert_eq!(preview.frame().find("n").unwrap().text, "0");
    preview.unmount().unwrap();
}

#[cfg(louvre_workers)]
#[test]
fn async_queries_dispatch_real_results_and_errors_on_the_ui_thread() {
    let pool = Pool::default();
    let mut app = runtime(
        &pool,
        r#"
        local db=require("./sqlite").open()
        local regex=require("./regex")
        local ui=require("ui")
        assert(regex.find("^A", "BBB") == nil)
        assert(regex.find(".*", "") == "")
        local result=ui.state("wait")
        return ui.component{key="async",onMount=function()
            db:queryAsync("read", "SELECT ? AS value", {"ORD-512"},function(rows,err)
                assert(not err)
                regex.findAsync("match","[0-9]+",rows[1].value,function(id,err2)
                    assert(not err2)
                    db:queryAsync("fail","SELECT * FROM missing",nil,function(_,problem)
                        assert(problem)
                        regex.findAsync("no-match", "^A", "BBB", function(nothing,lastErr)
                            assert(nothing==nil and lastErr==nil)
                            result:set(id)
                        end)
                    end)
                end)
            end)
        end,render=function() return ui.Text{id="id",text=result} end}
    "#,
    )
    .unwrap();
    let started = Instant::now();
    while app.frame().find("id").unwrap().text != "512"
        && started.elapsed() < Duration::from_secs(12)
    {
        std::thread::sleep(Duration::from_millis(4));
        app.poll().unwrap();
    }
    assert_eq!(app.frame().find("id").unwrap().text, "512");
    assert_eq!(app.pending_tasks(), 0);
    app.unmount().unwrap();
}

#[cfg(louvre_workers)]
#[test]
fn staging_keeps_old_clients_on_error_and_releases_removed_workers() {
    let pool = Pool::default();
    pool.stage(&workers(), || Ok::<_, ()>(())).unwrap();
    let call = || Invocation {
        package: "regex".into(),
        method: "is_match".into(),
        params: serde_json::json!({"pattern":"^abc$","text":"abc"}),
    };
    assert_eq!(pool.invoke(call(), None).unwrap(), true);
    let id = || {
        pool.clients.read().unwrap()["regex"]
            .worker
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .child
            .id()
    };
    let current = id();
    let mut next = workers();
    next.remove("regex");
    let failed: Result<()> = pool.stage(&next, || {
        assert!(pool.invoke(call(), None).is_err());
        Err("candidate failed".into())
    });
    assert!(failed.is_err());
    assert_eq!(id(), current);
    pool.stage(&workers(), || Ok::<_, ()>(())).unwrap();
    assert_eq!(id(), current);
    let dir = pool.clients.read().unwrap()["regex"]
        .worker
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        ._private
        .path()
        .to_path_buf();
    pool.stage(&next, || Ok::<_, ()>(())).unwrap();
    assert!(!dir.exists());
    assert!(pool.invoke(call(), None).is_err());
}

#[cfg(unix)]
fn fake(script: &str) -> Client {
    Client {
        data: None,
        image: Image {
            program: Program::External(B64.encode(format!("#!/bin/sh\nread -r input\n{script}\n"))),
            methods: BTreeSet::from(["get".into()]),
            approval: None,
        },
        worker: Mutex::default(),
    }
}

#[cfg(unix)]
#[test]
fn wrong_ids_exits_malformed_replies_and_stalled_workers_are_retired() {
    let call = || Invocation {
        package: "fake".into(),
        method: "get".into(),
        params: Value::Null,
    };
    for script in [
        "exit 3",
        "echo garbage",
        r#"echo '{"protocol":1,"id":999,"outcome":{"ok":1}}'"#,
        "exec /bin/sleep 30",
    ] {
        let client = fake(script);
        let start = Instant::now();
        let err = client.call(call(), None).unwrap_err();
        if script.contains("sleep") {
            assert!(err.to_string().contains("timed out"), "{err}");
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(client.worker.lock().unwrap().is_none());
    }
}

#[cfg(louvre_workers)]
#[test]
fn a_revoked_client_cannot_reuse_an_existing_process_or_embed_dev_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let sha = "a".repeat(64);
    let stamp = tmp.path().join(&sha);
    fs::write(&stamp, &sha).unwrap();
    let mut image = workers().remove("regex").unwrap();
    image.approval = Some(stamp.clone());
    let packed = serde_json::to_string(&image).unwrap();
    assert!(!packed.contains(&sha));
    let deployed: Image = serde_json::from_str(&packed).unwrap();
    assert!(deployed.approval.is_none());
    let client = Client {
        image,
        worker: Mutex::default(),
        data: None,
    };
    let call = || Invocation {
        package: "regex".into(),
        method: "is_match".into(),
        params: serde_json::json!({"pattern":"abc","text":"abc"}),
    };
    assert_eq!(client.call(call(), None).unwrap(), true);
    fs::remove_file(stamp).unwrap();
    assert!(
        client
            .call(call(), None)
            .unwrap_err()
            .to_string()
            .contains("revoked")
    );
    assert!(client.worker.lock().unwrap().is_none());
}

#[test]
fn startup_only_retries_transient_executable_locks() {
    use std::io::ErrorKind;
    let mut attempts = 0;
    let success = spawn_worker(|| {
        attempts += 1;
        if attempts <= 3 {
            Err(ErrorKind::ExecutableFileBusy.into())
        } else {
            Ok(17)
        }
    })
    .unwrap();
    assert_eq!((success, attempts), (17, 4));
    attempts = 0;
    let fail: std::io::Result<()> = spawn_worker(|| {
        attempts += 1;
        Err(ErrorKind::PermissionDenied.into())
    });
    assert_eq!(fail.unwrap_err().kind(), ErrorKind::PermissionDenied);
    assert_eq!(attempts, 1);
}

#[cfg(louvre_workers)]
#[test]
fn independent_pools_start_workers_in_parallel() {
    let gate = std::sync::Barrier::new(6);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                let pool = Pool::default();
                let mut extensions = workers();
                extensions.remove("sqlite");
                pool.stage(&extensions, || Ok::<_, ()>(())).unwrap();
                gate.wait();
                for n in 0..3 {
                    let args = Invocation {
                        package: "regex".into(),
                        method: "is_match".into(),
                        params: serde_json::json!({"pattern": r"^ORD-\d+$", "text": format!("ORD-{n}")}),
                    };
                    assert_eq!(pool.invoke(args, None).unwrap(), true);
                    pool.stage(&Images::default(), || Ok::<_, ()>(())).unwrap();
                    pool.stage(&extensions, || Ok::<_, ()>(())).unwrap();
                }
            });
        }
    });
}

#[cfg(target_os = "linux")]
#[test]
fn linux_starts_an_executable_after_the_writer_closes() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("worker");
    fs::write(&exe, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let mut writer = Some(fs::OpenOptions::new().write(true).open(&exe).unwrap());
    let mut attempts = 0;
    let mut cmd = Command::new(exe);
    let mut child = spawn_worker(|| {
        attempts += 1;
        let result = cmd.spawn();
        drop(writer.take());
        result
    })
    .unwrap();
    assert!(child.wait().unwrap().success());
    assert!(
        attempts >= 2,
        "Linux must refuse the first exec while the file is writable"
    );
}
