//! Explicit, bounded headless interactions. The inspector still does not print
//! field contents, either on success or when comparing a failed expectation.
use crate::{Result, project};
use louvre_ui::{Event, Runtime};
use serde::Deserialize;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Press {
        id: String,
    },
    Input {
        id: String,
        text: String,
    },
    Submit {
        id: String,
    },
    Value {
        id: String,
        value: f32,
    },
    Row {
        id: String,
        index: usize,
        key: String,
    },
    Shortcut {
        chord: String,
    },
    Expect {
        id: String,
        present: Option<bool>,
        text: Option<String>,
        checked: Option<bool>,
        disabled: Option<bool>,
        value: Option<f32>,
        #[serde(default)]
        timeout_ms: u64,
    },
}

pub(crate) struct Replay(Vec<Step>);

impl Replay {
    pub(crate) fn read(path: &Path) -> Result<Self> {
        let source = project::read(path, 1024 * 1024)?;
        let steps: Vec<Step> = serde_json::from_str(&source)
            .map_err(|e| crate::fail(path, format!("invalid event list ({e})")))?;
        if !(1..=1024).contains(&steps.len()) {
            return Err("replay expects 1 to 1024 events".into());
        }
        let mut total = 0;
        for step in &steps {
            match step {
                Step::Row { index: 0, .. } => return Err("row indices start at one".into()),
                Step::Expect {
                    present,
                    text,
                    checked,
                    disabled,
                    value,
                    timeout_ms,
                    ..
                } => {
                    if *present == Some(false)
                        && (text.is_some()
                            || checked.is_some()
                            || disabled.is_some()
                            || value.is_some())
                    {
                        return Err("absent controls cannot have expected properties".into());
                    }
                    if *timeout_ms > 30_000 {
                        return Err("replay timeout_ms exceeds 30000".into());
                    }
                    total += timeout_ms;
                    if total > 120_000 {
                        return Err("total replay wait exceeds 120000 ms".into());
                    }
                }
                _ => {}
            }
        }
        Ok(Self(steps))
    }

    pub(crate) fn run(self, app: &mut Runtime) -> Result<()> {
        for (i, step) in self.0.into_iter().enumerate() {
            step.apply(app)
                .map_err(|e| format!("replay step {} failed: {e}", i + 1))?;
        }
        Ok(())
    }
}

impl Step {
    fn apply(self, app: &mut Runtime) -> Result<()> {
        match self {
            Step::Press { id } => app.dispatch(&id, Event::Press)?,
            Step::Input { id, text } => app.dispatch(&id, Event::Text(text))?,
            Step::Submit { id } => app.dispatch(&id, Event::Submit)?,
            Step::Value { id, value } => app.dispatch(&id, Event::Value(value))?,
            Step::Row { id, index, key } => app.dispatch(
                &id,
                Event::Row {
                    index: index - 1,
                    key,
                },
            )?,
            Step::Shortcut { chord } => {
                if !app.shortcut(&chord)? {
                    return Err("unhandled shortcut".into());
                }
            }
            Step::Expect {
                id,
                present,
                text,
                checked,
                disabled,
                value,
                timeout_ms,
            } => {
                let deadline = Instant::now() + Duration::from_millis(timeout_ms);
                loop {
                    app.poll()?;
                    let matches = match app.frame().find(&id) {
                        None => present == Some(false),
                        Some(n) => {
                            present != Some(false)
                                && text.as_ref().is_none_or(|t| *t == n.text)
                                && disabled.is_none_or(|v| v == n.disabled)
                                && checked.is_none_or(|v| v == n.checked)
                                && value.is_none_or(|v| v == n.value)
                        }
                    };
                    if matches {
                        return Ok(());
                    }
                    if Instant::now() >= deadline {
                        return Err(format!("expectation did not match #{id}").into());
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
        app.poll()?;
        Ok(())
    }
}
