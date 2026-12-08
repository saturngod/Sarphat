//! The five reading themes (port of `sarphat/ui/theme.py`).

use gpui::{rgb, rgba, Hsla};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface2: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub highlight: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub mark_yellow: Hsla,
}

#[allow(clippy::too_many_arguments)]
fn p(
    _name: &'static str,
    bg: u32,
    surface: u32,
    surface2: u32,
    text: u32,
    muted: u32,
    border: u32,
    accent: u32,
    accent_text: u32,
    highlight: u32,
    dark: bool,
) -> Palette {
    Palette {
        bg: rgb(bg).into(),
        surface: rgb(surface).into(),
        surface2: rgb(surface2).into(),
        text: rgb(text).into(),
        muted: rgb(muted).into(),
        border: rgb(border).into(),
        accent: rgb(accent).into(),
        accent_text: rgb(accent_text).into(),
        highlight: rgba(highlight).into(),
        danger: rgb(0xC0392B).into(),
        success: rgb(0x2E7D4F).into(),
        mark_yellow: rgba(if dark { 0xE0C04A55 } else { 0xF5D54A66 }).into(),
    }
}

pub const THEMES: [&str; 5] = ["light", "paper", "dusk", "night", "black"];

pub fn palette(name: &str, os_dark: bool) -> Palette {
    let key = if THEMES.contains(&name) {
        name
    } else if os_dark {
        "night"
    } else {
        "light"
    };
    match key {
        "paper" => p(
            "paper", 0xF7F1E3, 0xEFE7D4, 0xE6DCC4, 0x2E261A, 0x6B5E48, 0xD9CCAE, 0x1B5F67, 0xFFFFFF, 0x1B5F672E, false,
        ),
        "dusk" => {
            p("dusk", 0x3A3D40, 0x44484B, 0x4E5255, 0xE6E6E3, 0xB0B3B0, 0x5A5E61, 0x5FB3BC, 0x10282B, 0x5FB3BC4D, true)
        }
        "night" => {
            p("night", 0x1C1F21, 0x25292B, 0x2E3335, 0xDADDDC, 0x9AA2A3, 0x3A4043, 0x5FB3BC, 0x0E2326, 0x5FB3BC4D, true)
        }
        "black" => {
            p("black", 0x000000, 0x111314, 0x1B1E1F, 0xD6D9D8, 0x8E9596, 0x2A2E30, 0x5FB3BC, 0x001A1D, 0x5FB3BC52, true)
        }
        _ => p(
            "light", 0xFFFFFF, 0xF6F7F7, 0xECEFEF, 0x1B1F1F, 0x5B6566, 0xDCE1E1, 0x1F6F78, 0xFFFFFF, 0x1F6F782E, false,
        ),
    }
}

pub const READING_FONTS: [&str; 2] = ["Noto Sans Myanmar", "Padauk"];

pub fn margin(name: &str) -> f32 {
    match name {
        "narrow" => 24.0,
        "wide" => 110.0,
        _ => 56.0,
    }
}
