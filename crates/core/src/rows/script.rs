//! Turn a small, already fetched page into an immutable virtual list source.
//! There are no Lua references or calls on the paint path.
use super::{Row, Rows};
use mlua::{Error, Lua, Result, Table, Value};
use std::{cell::Cell, collections::HashSet, rc::Rc};

const MAX_ROWS: usize = 1024;
const MAX_COLS: usize = 256;
const PAGE_BYTES: usize = 2 * 1024 * 1024;
const LIVE_BYTES: usize = 16 * 1024 * 1024;

// Lua accounts for userdata, but not for heap strings retained by Rust.
// A frame can outlive its VM, so release the reservation with the last reader.
struct Reservation {
    bytes: usize,
    live: Rc<Cell<usize>>,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        self.live.set(self.live.get() - self.bytes);
    }
}

fn dense(t: &Table, limit: usize) -> Result<usize> {
    let len = t.raw_len();
    if len > limit {
        return Err(Error::runtime("ui.rows page or column limit exceeded"));
    }
    let mut count = 0;
    t.for_each::<Value, Value>(|key, _| {
        if !matches!(key, Value::Integer(i) if i>0 && (i as usize)<=len) {
            return Err(Error::runtime("ui.rows expects dense arrays"));
        }
        count += 1;
        Ok(())
    })?;
    if count != len {
        return Err(Error::runtime("ui.rows expects dense arrays"));
    }
    Ok(len)
}

fn read(value: Value, used: &mut usize) -> Result<String> {
    let Value::String(bytes) = value else {
        return Err(Error::runtime("ui.rows expects UTF-8 strings"));
    };
    *used += bytes.as_bytes().len() + std::mem::size_of::<String>();
    if *used > PAGE_BYTES {
        return Err(Error::runtime("ui.rows page exceeds 2 MiB"));
    }
    Ok(bytes.to_str()?.to_string())
}

fn capture(lua: &Lua, source: Table, live: Rc<Cell<usize>>) -> Result<Rows> {
    let size = dense(&source, MAX_ROWS)?;
    let mut used = 128 + size * std::mem::size_of::<Row>();
    let mut rows = Vec::with_capacity(size);
    let mut keys = HashSet::with_capacity(size);
    let mut columns = None;
    for i in 1..=size {
        let item: Table = source.raw_get(i)?;
        let key = read(item.raw_get("key")?, &mut used)?;
        if key.trim().is_empty() || key.len() > 1024 || !keys.insert(key.clone()) {
            return Err(Error::runtime(
                "ui.rows needs unique non-empty keys up to 1024 bytes",
            ));
        }
        let values: Table = item.raw_get("cells")?;
        let n = dense(&values, MAX_COLS)?;
        if n == 0 || *columns.get_or_insert(n) != n {
            return Err(Error::runtime(
                "ui.rows needs a consistent positive column count",
            ));
        }
        let mut cells = Vec::with_capacity(n);
        for j in 1..=n {
            cells.push(read(values.raw_get(j)?, &mut used)?);
        }
        rows.push(Row { key, cells });
    }
    if live.get() + used > LIVE_BYTES {
        lua.gc_collect()?;
        if live.get() + used > LIVE_BYTES {
            return Err(Error::runtime("ui.rows live page budget exceeded"));
        }
    }
    live.set(live.get() + used);
    let hold = Reservation { bytes: used, live };
    Ok(Rows::new(size, move |index| {
        let _hold = &hold;
        rows[index].clone()
    }))
}

pub(crate) fn install(lua: &Lua, bridge: &Table) -> Result<()> {
    let live = Rc::new(Cell::new(0));
    bridge.set(
        "rows",
        lua.create_function(move |lua, table: Table| {
            lua.create_userdata(capture(lua, table, live.clone())?)
        })?,
    )
}
