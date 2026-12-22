//! Compare the same Luau script with and without component memoization.
//! This measures event to committed immutable frame, not display latency.
use louvre_demos::{ORDERS, orders};
use louvre_ui::{Event, Host, Result, headless::Headless};
use std::time::Instant;

const WARMUP: usize = 100;
const SAMPLES: usize = 2000;

fn run(cached: bool) -> Result<()> {
    let mut host = Host::new();
    let metrics = orders::register(&mut host)?;
    let source = if cached {
        ORDERS.to_owned()
    } else {
        ORDERS.replace("ui.component{", "ui.component{cache=false,")
    };
    let start = Instant::now();
    let mut rt = host.load(&source)?;
    let mounted = start.elapsed();
    let mut surface = Headless::default();
    rt.render(&mut surface);
    let visible = surface.visible_rows("orders", 0)?.len();
    assert_eq!(metrics.reads(), visible);
    assert_eq!(metrics.queries(), 1);
    let mut samples = Vec::new();
    let mut reused = 0;
    let mut renders = 0;
    for i in 0..WARMUP + SAMPLES {
        let index = 7919 * i % orders::COUNT;
        let key = format!("OD-{:06}", index + 1);
        let event = Event::Row {
            index,
            key: key.clone(),
        };
        let start = Instant::now();
        rt.dispatch("orders", event)?;
        let elapsed = start.elapsed();
        assert!(rt.frame().find("selection").unwrap().text.contains(&key));
        if i >= WARMUP {
            samples.push(elapsed.as_nanos());
            reused += rt.frame().stats.reused;
            renders += rt.frame().stats.rendered_components;
        }
    }
    assert!(if cached {
        renders == SAMPLES
    } else {
        renders > SAMPLES
    });
    samples.sort_unstable();
    let micros = |p| samples[SAMPLES * p / 100] as f64 / 1000.;
    assert_eq!(metrics.queries(), 1);
    assert_eq!(metrics.reads(), visible + SAMPLES + WARMUP);
    println!(
        "cache={cached} rows={} viewport={} queries={} samples={} mount={:.3}ms p50={:.2}us p95={:.2}us p99={:.2}us reused={:.1}/{} rendered={:.1}",
        orders::COUNT,
        visible,
        metrics.queries(),
        SAMPLES,
        mounted.as_secs_f64() * 1000.,
        micros(50),
        micros(95),
        micros(99),
        reused as f64 / SAMPLES as f64,
        rt.frame().stats.nodes,
        renders as f64 / SAMPLES as f64
    );
    Ok(())
}

fn main() -> Result<()> {
    let rounds = std::env::args()
        .nth(1)
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|_| louvre_ui::Error::new("expected a positive number of rounds"))?
        .unwrap_or(1);
    if rounds == 0 {
        return Err(louvre_ui::Error::new("rounds must be positive"));
    }
    // Alternate the order to reduce bias from cold caches and CPU boost.
    for i in 0..rounds {
        let cached_first = i % 2 == 1;
        run(cached_first)?;
        run(!cached_first)?;
    }
    Ok(())
}
