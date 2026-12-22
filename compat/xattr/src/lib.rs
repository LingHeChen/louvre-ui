//! zed-async-tar 0.5 uses xattr 0.2, which no longer compiles with Linux
//! libc >= 0.2.190. Keep its set() operation intact until GPUI updates tar.
#![forbid(unsafe_code)]
pub use xattr_current::set;
