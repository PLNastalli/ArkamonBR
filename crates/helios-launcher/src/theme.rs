use gpui::{Div, FontWeight, Hsla, div, prelude::*, px, rgba, rgb, white};

pub const FONT_BOOK: &str = "Nunito Sans";
pub const FONT_MEDIUM: &str = "Nunito Sans";
pub const FONT_RINGBEARER: &str = "Ringbearer";

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn a(hex: u32, alpha: f32) -> Hsla {
    let base: Hsla = rgb(hex).into();
    base.opacity(alpha)
}

pub fn wa(alpha: f32) -> Hsla {
    white().opacity(alpha)
}

pub fn font_medium() -> &'static str {
    FONT_MEDIUM
}

pub fn font_book() -> &'static str {
    FONT_BOOK
}

/// 40x20 toggle switch visual, mirrors launcher.css .toggleSwitch.
pub fn toggle_switch(checked: bool, muted: bool) -> Div {
    let track = if checked {
        c(0x1f8c0b)
    } else {
        wa(0.35)
    };
    let border = if checked { c(0x1f8c0b) } else { a(0x7e7e7e, 0.57) };
    let mut root = div()
        .flex_none()
        .w(px(40.))
        .h(px(20.))
        .rounded(px(50.))
        .border_1()
        .border_color(border)
        .bg(track)
        .relative()
        .child(
            div()
                .absolute()
                .top(px(2.5))
                .left(if checked { px(18.5) } else { px(3.) })
                .w(px(16.))
                .h(px(13.))
                .rounded(px(50.))
                .bg(white())
                .shadow_sm(),
        );
    if muted {
        root = root.opacity(0.5);
    }
    root
}

pub fn bold() -> FontWeight {
    FontWeight::BOLD
}

pub fn heavy() -> FontWeight {
    FontWeight::EXTRA_BOLD
}

/// Transparent clickable span with hover glow for text buttons.
pub fn ghost_text(label: impl Into<gpui::SharedString>) -> Div {
    div()
        .cursor_pointer()
        .child(label.into())
        .hover(|s| s.opacity(0.8))
}

pub fn hline(alpha: f32) -> Div {
    div().h(px(1.)).w_full().bg(wa(alpha))
}

/// Colored Microsoft logo (four squares) built from primitives since the GPUI
/// SVG pipeline paints sprites with a single tint color.
pub fn microsoft_logo(size: f32) -> Div {
    let cell = (size - 1.0) / 2.0;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(size))
        .h(px(size))
        .mr(px(6.))
        .child(
            div()
                .flex()
                .flex_row()
                .child(div().w(px(cell)).h(px(cell)).bg(rgb(0xf35325)))
                .child(div().w(px(cell)).h(px(cell)).ml(px(1.)).bg(rgb(0x81bc06))),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .mt(px(1.))
                .child(div().w(px(cell)).h(px(cell)).bg(rgb(0x05a6f0)))
                .child(div().w(px(cell)).h(px(cell)).ml(px(1.)).bg(rgb(0xffba08))),
        )
}

