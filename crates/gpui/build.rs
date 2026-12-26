#[path = "../runtime_config.rs"]
mod runtime_config;

fn main() {
    // Track a kit change even when an alternating series of temporary
    // workspaces uses the same Cargo target directory.
    let _ = option_env!("LOUVRE_BUILD_INPUT");
    runtime_config::configure();
}
