#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    louvre_cli::entry(env!("CARGO_BIN_NAME"))
}
