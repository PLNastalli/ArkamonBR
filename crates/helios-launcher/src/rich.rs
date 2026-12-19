use std::rc::Rc;

use gpui::{App, ClickEvent, FontWeight, Hsla, SharedString, Window, div, prelude::*, px, rgba, rgb};

#[derive(Clone, Debug)]
pub enum RichItem {
    Text {
        text: String,
        bold: bool,
        italic: bool,
        code: bool,
        link: Option<String>,
        heading: u8,
    },
    Break,
    Bullet,
}

struct ParseState {
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<String>,
    heading: u8,
    skip_depth: u32,
}

fn push_text(items: &mut Vec<RichItem>, st: &ParseState, raw: &str) {
    if raw.is_empty() || st.skip_depth > 0 {
        return;
    }
    let decoded = html_escape::decode_html_entities(raw).to_string();
    let text = decoded.replace('\u{a0}', " ");
    if text.trim().is_empty() && text.contains('\n') {
        return;
    }
    items.push(RichItem::Text {
        text,
        bold: st.bold || st.heading > 0,
        italic: st.italic,
        code: st.code,
        link: st.link.clone(),
        heading: st.heading,
    });
}

fn push_break(items: &mut Vec<RichItem>) {
    if !matches!(items.last(), None | Some(RichItem::Break)) {
        items.push(RichItem::Break);
    }
}

/// Parses a lenient subset of HTML (as produced by WordPress RSS feeds and
/// launcher overlay strings) into a flat list of blocks/inline runs.
pub fn parse_html(html: &str) -> Vec<RichItem> {
    let mut items: Vec<RichItem> = Vec::new();
    let mut st = ParseState {
        bold: false,
        italic: false,
        code: false,
        link: None,
        heading: 0,
        skip_depth: 0,
    };
    let bytes = html.as_bytes();
    let mut i = 0usize;
    let mut text_start = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(rel_end) = html[i..].find('>') else { break };
            let tag_end = i + rel_end;
            push_text(&mut items, &st, &html[text_start..i]);
            let raw_tag = html[i + 1..tag_end].trim();
            let closing = raw_tag.starts_with('/');
            let body = raw_tag.trim_start_matches('/').trim();
            let name_end = body
                .find(|c: char| c.is_whitespace() || c == '/')
                .unwrap_or(body.len());
            let name = body[..name_end].to_ascii_lowercase();
            let rest = &body[name_end..];

            match name.as_str() {
                "script" | "style" => {
                    if closing {
                        st.skip_depth = st.skip_depth.saturating_sub(1);
                    } else if !raw_tag.ends_with('/') {
                        st.skip_depth += 1;
                    }
                }
                "br" => push_break(&mut items),
                "p" | "div" | "tr" | "table" | "blockquote" | "section" => {
                    if closing {
                        push_break(&mut items);
                    } else {
                        push_break(&mut items);
                    }
                }
                "ul" | "ol" => {
                    push_break(&mut items);
                }
                "li" => {
                    if closing {
                        push_break(&mut items);
                    } else {
                        push_break(&mut items);
                        items.push(RichItem::Bullet);
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    push_break(&mut items);
                    if closing {
                        st.heading = 0;
                    } else {
                        st.heading = name[1..].parse::<u8>().unwrap_or(1);
                    }
                }
                "strong" | "b" => st.bold = !closing,
                "em" | "i" => st.italic = !closing,
                "code" | "tt" | "pre" => st.code = !closing,
                "a" => {
                    if closing {
                        st.link = None;
                    } else {
                        let href = extract_attr(rest, "href");
                        st.link = href.filter(|h| !h.is_empty() && h != "#");
                    }
                }
                "img" => {
                    let alt = extract_attr(rest, "alt").unwrap_or_default();
                    if !alt.is_empty() {
                        push_text(&mut items, &st, &format!("[{}]", alt));
                    }
                }
                _ => {}
            }
            i = tag_end + 1;
            text_start = i;
        } else {
            i += 1;
        }
    }
    push_text(&mut items, &st, &html[text_start..]);
    // Trim trailing breaks
    while matches!(items.last(), Some(RichItem::Break)) {
        items.pop();
    }
    items
}

fn extract_attr(rest: &str, attr: &str) -> Option<String> {
    let lower = rest.to_ascii_lowercase();
    let idx = lower.find(&format!("{}=", attr))?;
    let after = &rest[idx + attr.len() + 1..];
    let after = after.trim_start();
    let quote = after.chars().next()?;
    if quote == '"' || quote == '\'' {
        let inner = &after[1..];
        let end = inner.find(quote)?;
        Some(html_escape::decode_html_entities(&inner[..end]).to_string())
    } else {
        let end = after.find(|c: char| c.is_whitespace()).unwrap_or(after.len());
        Some(after[..end].to_string())
    }
}

fn md_emit(buf: &mut String, bold: bool, out: &mut Vec<RichItem>, heading: u8) {
    if !buf.is_empty() {
        out.push(RichItem::Text {
            text: std::mem::take(buf),
            bold,
            italic: false,
            code: false,
            link: None,
            heading,
        });
    }
}

fn inline_md(text: &str, heading: u8, out: &mut Vec<RichItem>) {
    let mut bold = false;
    let mut rest = text;
    let mut buf = String::new();
    while !rest.is_empty() {
        if let Some(stripped) = rest.strip_prefix("**") {
            md_emit(&mut buf, bold, out, heading);
            bold = !bold;
            rest = stripped;
        } else if let Some(stripped) = rest.strip_prefix('`') {
            if let Some(end) = stripped.find('`') {
                md_emit(&mut buf, bold, out, heading);
                out.push(RichItem::Text {
                    text: stripped[..end].to_string(),
                    bold,
                    italic: false,
                    code: true,
                    link: None,
                    heading,
                });
                rest = &stripped[end + 1..];
            } else {
                buf.push('`');
                rest = stripped;
            }
        } else if rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                let after = &rest[close + 2..];
                if let Some(endp) = after.find(')') {
                    md_emit(&mut buf, bold, out, heading);
                    out.push(RichItem::Text {
                        text: rest[1..close].to_string(),
                        bold,
                        italic: false,
                        code: false,
                        link: Some(after[..endp].to_string()),
                        heading,
                    });
                    rest = &after[endp + 1..];
                    continue;
                }
            }
            buf.push('[');
            rest = &rest[1..];
        } else {
            let ch = rest.chars().next().unwrap();
            buf.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    md_emit(&mut buf, bold, out, heading);
}

/// Lightweight Markdown renderer for GitHub release notes.
pub fn parse_markdown(md: &str) -> Vec<RichItem> {
    let mut items: Vec<RichItem> = Vec::new();
    let mut in_code = false;
    for raw_line in md.lines() {
        let trimmed_end = raw_line.trim_end();
        let trimmed = trimmed_end.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            items.push(RichItem::Text {
                text: trimmed_end.to_string(),
                bold: false,
                italic: false,
                code: true,
                link: None,
                heading: 0,
            });
            items.push(RichItem::Break);
            continue;
        }
        if trimmed.is_empty() {
            push_break(&mut items);
            continue;
        }
        let mut heading = 0u8;
        let mut content = trimmed;
        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|c| *c == '#').count().min(6) as u8;
            heading = hashes.max(1);
            content = trimmed[hashes as usize..].trim_start();
        }
        if content.starts_with("- ") || content.starts_with("* ") || content.starts_with("+ ") {
            push_break(&mut items);
            items.push(RichItem::Bullet);
            content = &content[2..];
        }
        inline_md(content, heading, &mut items);
        push_break(&mut items);
    }
    while matches!(items.last(), Some(RichItem::Break)) {
        items.pop();
    }
    items
}

pub fn plain_text(items: &[RichItem]) -> String {
    let mut out = String::new();
    for it in items {
        match it {
            RichItem::Text { text, .. } => out.push_str(text),
            RichItem::Break => out.push('\n'),
            RichItem::Bullet => out.push_str("• "),
        }
    }
    out
}

/// Renders rich items as wrapped flow lines with clickable links.
pub fn render_rich(
    items: &[RichItem],
    base_size: f32,
    color: Hsla,
    width: Option<gpui::Pixels>,
    on_link: Rc<dyn Fn(&str, &mut Window, &mut App)>,
) -> gpui::AnyElement {
    // Group items into paragraphs separated by Break.
    let mut paragraphs: Vec<Vec<RichItem>> = Vec::new();
    let mut current: Vec<RichItem> = Vec::new();
    for it in items {
        match it {
            RichItem::Break => {
                if !current.is_empty() {
                    paragraphs.push(std::mem::take(&mut current));
                }
            }
            other => current.push(other.clone()),
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }

    let mut col = div().flex().flex_col().text_color(color);
    if let Some(w) = width {
        col = col.w(w);
    } else {
        col = col.w_full();
    }

    let mut link_count: usize = 0;
    for para in paragraphs {
        let mut line = div().flex().flex_row().flex_wrap().items_start().w_full();
        let mut line_has_content = false;
        for it in para {
            match it {
                RichItem::Bullet => {
                    line = line.child(
                        div()
                            .flex_none()
                            .mr(px(4.))
                            .text_size(px(base_size))
                            .line_height(px(base_size + 6.0))
                            .child("•"),
                    );
                    line_has_content = true;
                }
                RichItem::Text { text, bold, italic, code, link, heading } => {
                    let mut size = base_size;
                    if heading > 0 {
                        size = match heading {
                            1 => base_size + 8.0,
                            2 => base_size + 6.0,
                            3 => base_size + 4.0,
                            _ => base_size + 2.0,
                        };
                    } else if code {
                        size = base_size + 0.5;
                    }
                    let mut span = div()
                        .text_size(px(size))
                        .line_height(px(size + 6.0))
                        .whitespace_normal()
                        .text_color(color);
                    if bold || heading > 0 {
                        span = span.font_weight(FontWeight::BOLD);
                    }
                    if italic {
                        span = span.italic();
                    }
                    if code {
                        span = span
                            .bg(rgba(0xffffff40))
                            .px(px(4.))
                            .rounded(px(3.))
                            .text_color(rgb(0xffffff));
                    }
                    if let Some(href) = link {
                        let h = href.clone();
                        let cb = on_link.clone();
                        link_count += 1;
                        let link_id = SharedString::from(format!("rich-link-{}-{}", link_count, href));
                        let mut lspan = div()
                            .id(link_id)
                            .text_size(px(size))
                            .line_height(px(size + 6.0))
                            .whitespace_normal()
                            .text_color(rgba(0xcacacabf))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgba(0xffffffbf)))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                cb(&h, window, cx);
                            });
                        if bold || heading > 0 {
                            lspan = lspan.font_weight(FontWeight::BOLD);
                        }
                        if italic {
                            lspan = lspan.italic();
                        }
                        line = line.child(lspan.child(text));
                        line_has_content = true;
                    } else {
                        // Text nodes keep their whitespace (including newlines -> spaces).
                        let clean = text.replace(['\n', '\r'], " ");
                        if clean.is_empty() {
                            continue;
                        }
                        line = line.child(span.child(clean));
                        line_has_content = true;
                    }
                }
                RichItem::Break => {}
            }
        }
        if line_has_content {
            col = col.child(line);
        }
    }
    col.into_any_element()
}
