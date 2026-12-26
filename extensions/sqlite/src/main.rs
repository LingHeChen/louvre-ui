#![forbid(unsafe_code)]

fn main() -> std::io::Result<()> {
    louvre_sqlite::serve()
}
