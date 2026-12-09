//! Icons, fonts, samples and translations, embedded in the binary.

use gpui::{AssetSource, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "assets/"]
#[exclude = "*.txt"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Self::get(path).map(|f| f.data))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Self::iter().filter(|p| p.starts_with(path)).map(|p| p.to_string().into()).collect())
    }
}

/// The bundled reading fonts.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    ["fonts/NotoSansMyanmar-Variable.ttf", "fonts/Padauk-Regular.ttf", "fonts/Padauk-Bold.ttf"]
        .iter()
        .filter_map(|p| Assets::get(p).map(|f| f.data))
        .collect()
}

pub fn bytes(path: &str) -> Option<Cow<'static, [u8]>> {
    Assets::get(path).map(|f| f.data)
}
