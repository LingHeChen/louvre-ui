//! This example also builds unchanged outside the workspace. It only needs
//! the public core package and the standard library.
use louvre_ui::{Event, Frame, Host, Renderer, Result, headless::Headless};

struct Output;
impl Renderer for Output {
    type Output = String;

    fn present(&mut self, frame: &Frame) -> String {
        let mut text = Vec::new();
        frame.root.walk(&mut |node| {
            if node.kind == "Text" {
                text.push(node.text.as_str());
            }
        });
        text.join("\n")
    }
}

fn main() -> Result<()> {
    let mut host = Host::new();
    host.register("math.sum", |values: Vec<i32>| {
        Ok(values.into_iter().map(i64::from).sum::<i64>())
    })?;
    let mut app = host.load(include_str!("embedded.luau"))?;
    let mut viewport = Headless::default();
    app.render(&mut viewport);
    assert_eq!(app.render(&mut Output), "0");
    app.dispatch("sum", Event::Press)?;
    app.render(&mut viewport);
    assert!(viewport.bounds("sum").is_some());
    let text = app.render(&mut Output);
    assert_eq!(text, "42");
    println!("{text}");
    app.unmount()
}
