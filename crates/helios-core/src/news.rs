use chrono::DateTime;
use regex::Regex;

use crate::util;

#[derive(Clone, Debug, Default)]
pub struct NewsArticle {
    pub link: String,
    pub title: String,
    pub date: String,
    pub author: String,
    pub content: String,
    pub comments: String,
    pub comments_link: String,
}

fn extract_tag(item: &str, tag: &str) -> Option<String> {
    let open_variants = [format!("<{}>", tag), format!("<{} ", tag)];
    let start = open_variants
        .iter()
        .filter_map(|v| item.find(v.as_str()).map(|i| (i, tag.len() + 1)))
        .min_by_key(|(i, _)| *i)?;
    let after_open = start.0 + start.1;
    let gt = item[after_open..].find('>')? + after_open;
    let close = format!("</{}>", tag);
    let end = item[gt..].find(&close)? + gt;
    let mut text = item[gt + 1..end].trim().to_string();
    if let Some(inner) = text.strip_prefix("<![CDATA[") {
        if let Some(stripped) = inner.strip_suffix("]]>") {
            text = stripped.to_string();
        } else {
            text = inner.trim_end_matches("]]>").to_string();
        }
    }
    Some(html_escape::decode_html_entities(&text).to_string())
}

fn format_pub_date(raw: &str) -> String {
    if let Ok(dt) = DateTime::parse_from_rfc2822(raw) {
        let local = dt.with_timezone(&chrono::Local);
        return local.format("%b %-d, %Y, %-I:%M %p").to_string();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        let local = dt.with_timezone(&chrono::Local);
        return local.format("%b %-d, %Y, %-I:%M %p").to_string();
    }
    for fmt in ["%d %B %Y %H:%M:%S", "%d %b %Y %H:%M:%S"] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw.trim(), fmt) {
            return naive.format("%b %-d, %Y, %-I:%M %p").to_string();
        }
    }
    raw.to_string()
}

fn host_of(url: &str) -> String {
    if let Some(idx) = url.find("://") {
        let rest = &url[idx + 3..];
        let host = rest.split('/').next().unwrap_or(rest);
        return format!("{}://{}/", &url[..idx], host);
    }
    String::new()
}

fn fix_relative_src(content: &str, host: &str) -> String {
    let Ok(re) = Regex::new(r#"src="(?!http://|https://)([^"]+)""#) else {
        return content.to_string();
    };
    re.replace_all(content, |caps: &regex::Captures| {
        let path = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        format!(r#"src="{}{}""#, host, path.trim_start_matches('/'))
    })
    .into_owned()
}

/// Mirrors loadNews() in landing.js. Returns None on failure (news === null).
pub fn load_news(rss_url: &str) -> Option<Vec<NewsArticle>> {
    if rss_url.is_empty() {
        return None;
    }
    let resp = util::http_quick().get(rss_url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let xml = resp.text().ok()?;
    let host = host_of(rss_url);
    let mut articles = Vec::new();
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("<item>") {
        let after = &rest[start + 6..];
        let Some(end) = after.find("</item>") else {
            break;
        };
        let item = &after[..end];
        rest = &after[end + 7..];

        let title = extract_tag(item, "title").unwrap_or_default();
        let link = extract_tag(item, "link").unwrap_or_default();
        let pub_date = extract_tag(item, "pubDate").unwrap_or_default();
        let date = format_pub_date(&pub_date);
        let author = extract_tag(item, "dc:creator").unwrap_or_default();
        let comments_count = extract_tag(item, "slash:comments").unwrap_or_else(|| "0".into());
        let comments_count_trim = comments_count.trim().to_string();
        let plural = if comments_count_trim == "1" { "" } else { "s" };
        let comments = format!("{} Comment{}", comments_count_trim, plural);
        let content_raw = extract_tag(item, "content:encoded")
            .or_else(|| extract_tag(item, "description"))
            .unwrap_or_default();
        let content = fix_relative_src(&content_raw, &host);
        articles.push(NewsArticle {
            comments_link: format!("{}#comments", link),
            link,
            title,
            date,
            author,
            content,
            comments,
        });
    }
    Some(articles)
}
