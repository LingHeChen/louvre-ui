pub(crate) mod script;
use std::rc::Rc;

/// A row key is stable across sorting and filtering. Indices are zero-based in Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    pub cells: Vec<String>,
}

impl Row {
    pub fn new(key: impl Into<String>, cells: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            key: key.into(),
            cells: cells.into_iter().map(Into::into).collect(),
        }
    }
}

/// A snapshot of an indexed, immutable data source. The reader is invoked only for
/// requested rows. Create a new Rows when the data or its order changes.
#[derive(Clone)]
pub struct Rows {
    len: usize,
    read: Rc<dyn Fn(usize) -> Row>,
}

impl Rows {
    pub fn new(len: usize, read: impl Fn(usize) -> Row + 'static) -> Self {
        Self {
            len,
            read: Rc::new(read),
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get(&self, index: usize) -> Option<Row> {
        (index < self.len).then(|| (self.read)(index))
    }
}

impl From<Vec<Row>> for Rows {
    fn from(rows: Vec<Row>) -> Self {
        Self::new(rows.len(), move |index| rows[index].clone())
    }
}

impl PartialEq for Rows {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.read, &other.read)
    }
}

impl mlua::UserData for Rows {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("len", |_, rows, ()| Ok(rows.len()));
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Column {
    pub title: String,
    pub width: f32,
    pub tabular: bool,
}

#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct Grid {
    pub source: Rows,
    pub columns: Vec<Column>,
    pub row_height: f32,
    pub header_height: f32,
    pub selected: Option<usize>,
    pub empty: String,
}

impl Grid {
    pub(crate) fn parse(t: &mlua::Table, list: bool) -> mlua::Result<Rc<Self>> {
        use crate::snapshot::number;
        let source = t
            .get::<mlua::AnyUserData>("source")?
            .borrow::<Rows>()?
            .clone();
        let mut columns = Vec::new();
        if let Some(items) = t.get::<Option<mlua::Table>>("columns")? {
            for column in items.sequence_values::<mlua::Table>() {
                let column = column?;
                let width = number(&column, "width", 150.)?;
                if !(1.0..=16_384.).contains(&width) || columns.len() >= 256 {
                    return Err(mlua::Error::runtime("invalid column count or width"));
                }
                columns.push(Column {
                    title: column.get("title")?,
                    width,
                    tabular: column.get::<Option<bool>>("tabular")?.unwrap_or(false),
                });
            }
        }
        if columns.is_empty() {
            if !list {
                return Err(mlua::Error::runtime("Table columns required"));
            }
            columns.push(Column {
                title: String::new(),
                width: 16384.,
                tabular: false,
            });
        }
        let row_height = number(t, "rowHeight", 38.)?;
        if !(12.0..=1000.).contains(&row_height) {
            return Err(mlua::Error::runtime("invalid row height"));
        }
        let selected = t
            .get::<Option<usize>>("selected")?
            .and_then(|n| n.checked_sub(1));
        if selected.is_some_and(|n| n >= source.len()) {
            return Err(mlua::Error::runtime("selection is outside the row source"));
        }
        Ok(Rc::new(Self {
            source,
            columns,
            row_height,
            header_height: if list { 0. } else { 36. },
            selected,
            empty: t.get::<Option<String>>("empty")?.unwrap_or_default(),
        }))
    }
}
