//! The same table gates payload validation and private worker dispatch.
//! Only the runtime compiler populates third-party entries in its private copy.
type Worker = fn() -> std::io::Result<()>;
const WORKERS: &[(&str, Worker)] = &[
    #[cfg(all(louvre_template, feature = "linked-sqlite"))]
    ("sqlite", louvre_sqlite::serve),
    #[cfg(all(louvre_template, feature = "linked-regex"))]
    ("regex", louvre_regex::serve),
    // LOUVRE_LINKED_LIBRARIES
];

pub(crate) fn find(key: &str) -> Option<Worker> {
    WORKERS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, worker)| *worker)
}
