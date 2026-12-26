use rusqlite::{
    Connection, OpenFlags,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params_from_iter,
    types::{Value as Sql, ValueRef},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    Open { name: String },
    Execute(Statement),
    Query(Statement),
    Close { handle: u32 },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Statement {
    handle: u32,
    sql: String,
    #[serde(default)]
    bindings: Value,
}
#[derive(Default)]
pub struct Store {
    connections: BTreeMap<u32, Connection>,
    next: u32,
    embedded: Option<(PathBuf, Arc<AtomicBool>)>,
}

fn connect(name: &str, root: Option<&Path>) -> Result<Connection, String> {
    let db = if name == ":memory:" {
        Connection::open_in_memory()
    } else {
        let stem = name
            .strip_suffix(".db")
            .ok_or("use :memory: or a .db file name")?;
        if stem.is_empty()
            || stem.len() > 80
            || !stem
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err("invalid database name".into());
        }
        let base = match root {
            Some(root) => root.to_owned(),
            None => {
                PathBuf::from(std::env::var_os("LOUVRE_DATA_DIR").ok_or("data directory missing")?)
            }
        };
        // macOS exposes /private/var as /var. SQLite's NOFOLLOW checks
        // every component, so resolve the host-selected directory only.
        #[cfg(unix)]
        let base = base.canonicalize().map_err(|e| e.to_string())?;
        let file = base.join(format!("db-{name}"));
        if file.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
            return Err("database must be an ordinary file".into());
        }
        Connection::open_with_flags(
            file,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
    }
    .map_err(|e| e.to_string())?;
    db.busy_timeout(Duration::from_millis(800))
        .map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;",
    )
    .map_err(|e| e.to_string())?;
    db.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0);
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024);
    db.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 64 * 1024);
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } | AuthAction::Pragma { .. } => {
            Authorization::Deny
        }
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }));
    Ok(db)
}

fn bindings(args: Value) -> Result<Vec<Sql>, String> {
    let values = match args {
        Value::Array(values) => values,
        Value::Null => vec![],
        Value::Object(fields) if fields.is_empty() => vec![],
        _ => return Err("expected an array of SQLite parameters".into()),
    };
    values
        .into_iter()
        .map(|v| {
            Ok(match v {
                Value::Null => Sql::Null,
                Value::Bool(b) => Sql::Integer(b.into()),
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        Sql::Integer(i)
                    } else {
                        Sql::Real(n.as_f64().ok_or("invalid number")?)
                    }
                }
                Value::String(s) => Sql::Text(s),
                _ => return Err("expected a scalar parameter".into()),
            })
        })
        .collect()
}

impl Store {
    pub fn embedded(path: PathBuf, cancelled: Arc<AtomicBool>) -> Self {
        Self {
            embedded: Some((path, cancelled)),
            ..Default::default()
        }
    }
    pub fn dispatch(&mut self, call: Call) -> Result<Value, String> {
        let (query, statement) = match call {
            Call::Open { name } => {
                if self.connections.len() >= 16 {
                    return Err("close a database before opening another".into());
                }
                let conn = connect(
                    &name,
                    self.embedded.as_ref().map(|(path, _)| path.as_path()),
                )?;
                if let Some((_, stop)) = &self.embedded {
                    let stop = stop.clone();
                    conn.progress_handler(1_000, Some(move || stop.load(Ordering::Relaxed)));
                }
                self.next = self.next.checked_add(1).ok_or("database handle overflow")?;
                self.connections.insert(self.next, conn);
                return Ok(json!(self.next));
            }
            Call::Close { handle } => return Ok(json!(self.connections.remove(&handle).is_some())),
            Call::Execute(stmt) => (false, stmt),
            Call::Query(stmt) => (true, stmt),
        };
        let db = self
            .connections
            .get(&statement.handle)
            .ok_or("SQLite handle is closed")?;
        let values = bindings(statement.bindings)?;
        let params = params_from_iter(values);
        if !query {
            return db
                .execute(&statement.sql, params)
                .map(|n| json!(n))
                .map_err(|e| e.to_string());
        }
        let mut stmt = db.prepare(&statement.sql).map_err(|e| e.to_string())?;
        if !stmt.readonly() {
            return Err("query requires a read-only statement".into());
        }
        let keys: Vec<_> = stmt.column_names().into_iter().map(String::from).collect();
        let mut rows = stmt.query(params).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let mut size = 0;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let mut entry = serde_json::Map::new();
            for (column, key) in keys.iter().enumerate() {
                let value = match row.get_ref(column).map_err(|e| e.to_string())? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(n) => json!(n),
                    ValueRef::Text(v) => json!(std::str::from_utf8(v).map_err(|e| e.to_string())?),
                    ValueRef::Blob(_) => return Err("convert blobs to hex in the query".into()),
                };
                if entry.insert(key.clone(), value).is_some() {
                    return Err("use distinct column aliases".into());
                }
            }
            size += serde_json::to_vec(&entry).map_err(|e| e.to_string())?.len() + 1;
            if size > louvre_native::MAX_FRAME - 128 || out.len() >= 10_000 {
                return Err("result too large, paginate with LIMIT".into());
            }
            out.push(Value::Object(entry));
        }
        Ok(Value::Array(out))
    }
}
