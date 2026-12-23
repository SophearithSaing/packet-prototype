use std::{borrow::Cow, sync::Arc};

use gpui::{App, FontWeight, Image, ImageFormat, div, img, prelude::*, px, rgb};
use gpui_component::{Theme, ThemeMode};

pub const INTER: &str = "Inter Variable";
pub const MONO: &str = "JetBrains Mono";
pub const INK: u32 = 0x171c1d;
pub const TEXT: u32 = 0x394344;
pub const MUTED: u32 = 0x5d6869;
pub const BORDER: u32 = 0xdce1df;
pub const CANVAS: u32 = 0xf6f7f6;
pub const PAPER: u32 = 0xffffff;
pub const FOCUS: u32 = 0x007e76;
pub const ACTIVE: u32 = 0x075e59;
pub const SELECTED: u32 = 0xd9f1ec;
pub const SUCCESS: u32 = 0x226936;
pub const ERROR: u32 = 0xac322c;

macro_rules! asset {
    ($file:literal) => {
        include_bytes!(concat!(
            "../../../packet-handoff/source/design-system/",
            $file
        ))
    };
}

pub fn init(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(include_bytes!("../assets/InterVariable.ttf")),
            Cow::Borrowed(asset!("fonts/JetBrainsMono-Variable.ttf")),
            Cow::Borrowed(asset!("icons/symbols-a3b740c3.ttf")),
        ])
        .expect("Could not register Packet fonts");

    Theme::change(ThemeMode::Light, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = INTER.into();
        theme.mono_font_family = MONO.into();
        theme.mono_font_size = px(14.);
        theme.border = rgb(BORDER).into();
        theme.caret = rgb(FOCUS).into();
        theme.foreground = rgb(TEXT).into();
        let style = &mut Arc::make_mut(&mut theme.highlight_theme).style;
        style.editor_background = Some(rgb(PAPER).into());
        style.editor_foreground = Some(rgb(TEXT).into());
        style.editor_active_line = Some(rgb(0xeff8f6).into());
        style.syntax = serde_json::from_value(serde_json::json!({
            "property": {"color": "#2b5476"},
            "string": {"color": "#327047"},
            "number": {"color": "#9b471b"},
            "boolean": {"color": "#9a3650"},
            "constant": {"color": "#9a3650"}
        }))
        .expect("Invalid editor colors");
    });
}

pub fn mark(size: f32) -> impl IntoElement {
    static MARK: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            asset!("brand/mark.svg").to_vec(),
        ))
    });
    img(MARK.clone()).size(px(size))
}

pub fn signature() -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(21.))
        .font_weight(FontWeight(720.))
        .text_color(rgb(INK))
        .child(mark(30.))
        .child("Packet")
}

pub fn icon(symbol: char) -> impl IntoElement {
    div()
        .font_family("Material Symbols Outlined 20pt")
        .text_size(px(19.))
        .child(symbol.to_string())
}
