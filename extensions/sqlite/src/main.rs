#![forbid(unsafe_code)]
mod database;
fn main() -> std::io::Result<()> {
    let mut store = database::Store::default();
    louvre_native::serve(move |call| store.dispatch(call))
}
