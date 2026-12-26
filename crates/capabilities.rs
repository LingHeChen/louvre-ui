//! Shared by the compiler and the target-specific runtime build script.
macro_rules! libraries {
    ($apply:ident) => {
        $apply!(
            "env",
            "app",
            "dirs",
            "path",
            "fs",
            "process",
            "time",
            "log",
            "system",
            "toml",
            "base64",
            "url",
            "uuid",
            "store",
            "collection",
            "i18n",
            "desktop",
            "window",
            "clipboard",
            "dialog",
            "screen",
            "shell",
            "notification",
            "shortcut",
            "menu",
        )
    };
}
pub(crate) use libraries;
macro_rules! names {
    ($($name:literal),+ $(,)?) => { &[$($name),+] };
}
pub const LIBRARIES: &[&str] = self::libraries!(names);
pub const SERVICES: &[&str] = &["http", "ws", "tcp", "udp", "sse", "tray"];
pub const RENDERERS: &[&str] = &["canvas", "grid", "image"];

// Used both to compile the prebuilt templates and to select the narrowest
// compatible one for a project. An unrecognized capability must widen.
pub const LIGHT: &[&str] = &[
    "env",
    "path",
    "time",
    "log",
    "uuid",
    "base64",
    "collection",
    "i18n",
];
pub const FILES: &[&str] = &["app", "dirs", "fs", "store", "toml", "url"];
pub fn preset(name: &str) -> Option<Vec<&'static str>> {
    match name {
        "core" => Some(Vec::new()),
        "light" => Some(LIGHT.to_vec()),
        "files" => Some([LIGHT, FILES].concat()),
        "http" => Some([LIGHT, FILES, &["http"]].concat()),
        _ => None,
    }
}
