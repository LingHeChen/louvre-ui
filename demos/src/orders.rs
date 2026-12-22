//! The data and query live entirely in this demo. The renderer sees only Rows.
use louvre_ui::{Host, Result, Row, Rows};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, rc::Rc};

pub const COUNT: usize = 50_000;
const STATUS: [&str; 4] = ["待发货", "运输中", "已完成", "已退款"];
const ACCOUNT: [&str; 7] = [
    "云栖设计",
    "望潮实验室",
    "野渡工作室",
    "山间书店",
    "微光影像",
    "晴川科技",
    "青禾工坊",
];
const REGION: [&str; 5] = ["上海", "杭州", "深圳", "成都", "南京"];

#[derive(Deserialize)]
struct Query {
    status: String,
    search: String,
    descending: bool,
}

struct Order {
    code: String,
    amount: u32,
    account: &'static str,
    status: &'static str,
    region: &'static str,
    day: usize,
}

impl Order {
    fn new(i: usize) -> Self {
        let id = i + 1;
        Self {
            code: format!("OD-{id:06}"),
            amount: ((id * 4327 % 25_000) + 200) as u32,
            account: ACCOUNT[id % ACCOUNT.len()],
            region: REGION[id % REGION.len()],
            status: STATUS[(i / 3 + i / 7) % STATUS.len()],
            day: (id * 7 % 31) + 1,
        }
    }
    fn row(&self) -> Row {
        Row::new(
            self.code.clone(),
            [
                self.code.clone(),
                self.account.into(),
                self.region.into(),
                format!("¥ {}.00", self.amount),
                self.status.into(),
                format!("12 月 {:02} 日", self.day),
            ],
        )
    }
}

#[derive(Serialize, Clone)]
struct Summary {
    total: usize,
    ready: usize,
    completed: usize,
}

#[derive(Default, Clone)]
pub struct Metrics {
    reads: Rc<Cell<usize>>,
    queries: Rc<Cell<usize>>,
}

impl Metrics {
    pub fn reads(&self) -> usize {
        self.reads.get()
    }
    pub fn queries(&self) -> usize {
        self.queries.get()
    }
}

pub fn register(host: &mut Host) -> Result<Metrics> {
    let orders = Rc::new((0..COUNT).map(Order::new).collect::<Vec<_>>());
    let summary = Summary {
        total: COUNT,
        ready: orders.iter().filter(|r| r.status == STATUS[0]).count(),
        completed: orders.iter().filter(|r| r.status == STATUS[2]).count(),
    };
    host.register("orders.summary", move |_: ()| Ok(summary.clone()))?;
    let metrics = Metrics::default();
    let counters = metrics.clone();
    host.register_rows("orders.find", move |query: Query| {
        counters.queries.set(counters.queries.get() + 1);
        let reads = counters.reads.clone();
        let orders = orders.clone();
        let needle = query.search.trim();
        let mut indices = orders
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                ((query.status.is_empty() || query.status == row.status)
                    && (needle.is_empty()
                        || row.code.contains(needle)
                        || row.account.contains(needle)
                        || row.region.contains(needle)))
                .then_some(i)
            })
            .collect::<Vec<_>>();
        if query.descending {
            indices.reverse();
        }
        Ok(Rows::new(indices.len(), move |i| {
            reads.set(reads.get() + 1);
            orders[indices[i]].row()
        }))
    })?;
    Ok(metrics)
}
