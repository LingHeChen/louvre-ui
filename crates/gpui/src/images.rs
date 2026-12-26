//! Resolve relative images against the app, independent of the shell's cwd.
use super::{Desktop, Error, HashMap, PathBuf, Result};
use gpui::{Image, ImageFormat};
use std::{path::Path, sync::Arc};

#[derive(Default, Clone)]
pub(super) struct Images {
    base: PathBuf,
    data: HashMap<String, Arc<Image>>,
}

#[cfg(louvre_cap = "image")]
impl Images {
    pub fn source(&self, name: &str) -> gpui::ImageSource {
        match self.data.get(name.strip_prefix("./").unwrap_or(name)) {
            Some(value) => value.clone().into(),
            None => self.base.join(name).into(),
        }
    }
}

impl Desktop {
    pub fn with_image_root(mut self, base: impl Into<PathBuf>) -> Self {
        self.images.base = base.into();
        self
    }

    /// Attach images without unpacking a native application into a temp directory.
    pub fn with_images(
        mut self,
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<Self> {
        for (path, bytes) in files {
            let ext = Path::new(&path)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let format = match ext.as_str() {
                "png" => ImageFormat::Png,
                "jpg" | "jpeg" => ImageFormat::Jpeg,
                "webp" => ImageFormat::Webp,
                "gif" => ImageFormat::Gif,
                "svg" => ImageFormat::Svg,
                "bmp" => ImageFormat::Bmp,
                "tif" | "tiff" => ImageFormat::Tiff,
                _ => return Err(Error::new(format!("unsupported image: {path}"))),
            };
            self.images
                .data
                .insert(path, Arc::new(Image::from_bytes(format, bytes)));
        }
        Ok(self)
    }
}
