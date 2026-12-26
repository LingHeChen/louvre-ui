#![forbid(unsafe_code)]
mod database;
pub fn serve() -> std::io::Result<()> {
    let mut store = database::Store::default();
    louvre_native::serve(move |call| store.dispatch(call))
}

/// Keep a separate data directory, connection table and interrupt flag per
/// client. Never set process-wide environment variables in the UI process.
pub fn embedded(
    path: std::path::PathBuf,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> impl FnMut(louvre_native::Request) -> std::io::Result<Vec<u8>> + Send {
    let mut store = database::Store::embedded(path, cancelled);
    move |request| louvre_native::reply(request, &mut |call| store.dispatch(call))
}
