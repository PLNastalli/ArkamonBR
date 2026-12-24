use std::io::Write as _;
use std::path::{Path, PathBuf};

use helios_core::util::{http, http_quick, LAUNCHER_VERSION};
use regex::Regex;
use serde::Deserialize;

use crate::app::GithubRelease;

const REPO_WEB: &str = "https://github.com/PLNastalli/ArkamonBR";
const RELEASES_LATEST_PAGE: &str = "https://github.com/PLNastalli/ArkamonBR/releases/latest";
const RELEASES_ATOM: &str = "https://github.com/PLNastalli/ArkamonBR/releases.atom";
const RELEASES_EXPANDED: &str = "https://github.com/PLNastalli/ArkamonBR/releases/expanded_assets";
const RELEASES_DOWNLOAD: &str = "https://github.com/PLNastalli/ArkamonBR/releases/download";
const RELEASES_LATEST_API: &str = "https://api.github.com/repos/PLNastalli/ArkamonBR/releases/latest";
const ASSET_NAME: &str = "ArkamonBR.exe";

#[derive(Deserialize)]
struct LatestRelease {
    #[serde(default)]
    tag_name: String,
}

pub fn update_dir() -> PathBuf {
    helios_core::paths::launcher_directory().join("update")
}

fn old_exe_path(exe: &Path) -> PathBuf {
    PathBuf::from(format!("{}.old", exe.display()))
}

/// Removes leftovers of a previous self-update (the `.old` executable and any
/// staged download). Call once at startup.
pub fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
    let _ = std::fs::remove_file(update_dir().join(ASSET_NAME));
}

// ---------------------------------------------------------------------------
// GitHub web endpoints (no API rate limit)
// ---------------------------------------------------------------------------
//
// The unauthenticated GitHub REST API allows only 60 requests/hour per IP;
// every launcher start plus every manual check used to spend from that bucket
// and the Updates tab ended up showing "You Are Running the Latest Version
// (HTTP 403 Forbidden)" while auto-update silently stopped working. The public
// release pages/feed below are not rate limited the same way, so the updater
// resolves the latest version, the changelog and the asset digest from them,
// keeping the API only as a fallback.

/// Extracts the tag from a `github.com/<owner>/<repo>/releases/tag/<tag>` URL.
fn tag_from_latest_url(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url).ok()?;
    let (_, tag) = u.path().rsplit_once("/releases/tag/")?;
    let tag = tag.trim_matches('/');
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

/// Latest stable (non-prerelease) release tag, resolved through GitHub's web
/// redirect (`/releases/latest` -> `/releases/tag/<tag>`).
pub fn latest_stable_tag_web() -> Option<String> {
    let resp = http_quick().get(RELEASES_LATEST_PAGE).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    tag_from_latest_url(resp.url().as_str())
}

fn latest_stable_tag_api() -> Option<String> {
    let resp = http_quick().get(RELEASES_LATEST_API).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let rel: LatestRelease = resp.json().ok()?;
    let tag = rel.tag_name.trim().to_string();
    if tag.is_empty() { None } else { Some(tag) }
}

/// Decodes XML/HTML character references (`&lt;`, `&#39;`, `&#x27;`, ...).
fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(semi) = tail.find(';') {
            let ent = &tail[1..semi];
            let decoded: Option<char> = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "amp" => Some('&'),
                "nbsp" => Some(' '),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = decoded {
                out.push(c);
                rest = &tail[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

fn strip_tags(s: &str) -> String {
    let re = Regex::new(r"(?s)<[^>]+>").unwrap();
    xml_unescape(&re.replace_all(s, ""))
}

/// Converts the HTML body of a GitHub release (from the releases.atom feed)
/// into the small markdown subset understood by `rich::parse_markdown`.
pub fn html_to_markdown(html: &str) -> String {
    let mut s = html.replace("\r\n", "\n");

    // Links first so their label/target survive the later tag cleanup.
    let re_a = Regex::new(r#"(?is)<a\s[^>]*href="([^"]*)"[^>]*>(.*?)</a>"#).unwrap();
    s = re_a
        .replace_all(&s, |c: &regex::Captures| {
            let href = c.get(1).map(|m| m.as_str()).unwrap_or("");
            let text = strip_tags(c.get(2).map(|m| m.as_str()).unwrap_or(""));
            format!("[{}]({})", text.split_whitespace().collect::<Vec<_>>().join(" "), href)
        })
        .into_owned();

    // Headings: <h1>..</h1> -> "# ..."
    let re_h = Regex::new(r"(?is)<h([1-6])[^>]*>(.*?)</h[1-6]>").unwrap();
    s = re_h
        .replace_all(&s, |c: &regex::Captures| {
            let level: usize = c.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(2);
            let inner = c.get(2).map(|m| m.as_str()).unwrap_or("");
            format!("\n{} {}\n", "#".repeat(level.clamp(1, 6)), inner.trim())
        })
        .into_owned();

    // List items: <li>...</li> -> "- ..."
    let re_li = Regex::new(r"(?is)<li[^>]*>(.*?)</li>").unwrap();
    s = re_li
        .replace_all(&s, |c: &regex::Captures| {
            let inner = c.get(1).map(|m| m.as_str()).unwrap_or("");
            format!("\n- {}\n", inner.split('\n').collect::<Vec<_>>().join(" ").trim())
        })
        .into_owned();

    // Inline formatting.
    s = Regex::new(r"(?i)</?(strong|b)>").unwrap().replace_all(&s, "**").into_owned();
    s = Regex::new(r"(?i)</?(em|i)>").unwrap().replace_all(&s, "*").into_owned();
    s = Regex::new(r"(?i)</?code>").unwrap().replace_all(&s, "`").into_owned();
    s = Regex::new(r"(?i)<br\s*/?>").unwrap().replace_all(&s, "\n").into_owned();
    s = Regex::new(r"(?i)</p>").unwrap().replace_all(&s, "\n\n").into_owned();
    s = Regex::new(r"(?i)<hr[^>]*>").unwrap().replace_all(&s, "\n---\n").into_owned();
    s = Regex::new(r"(?i)</(ul|ol|div|blockquote|table|tr|h[1-6])>")
        .unwrap()
        .replace_all(&s, "\n")
        .into_owned();
    s = Regex::new(r"(?s)<[^>]+>").unwrap().replace_all(&s, "").into_owned();
    s = xml_unescape(&s);

    // Normalise whitespace: trim line ends, keep at most one blank line.
    let mut out: Vec<String> = Vec::new();
    let mut blank = 0;
    for raw in s.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            if blank <= 1 {
                out.push(String::new());
            }
        } else {
            blank = 0;
            out.push(line.to_string());
        }
    }
    out.join("\n").trim().to_string()
}

/// Parses the GitHub releases Atom feed into the release list used by the
/// Updates/About tabs. `latest_stable` is the tag GitHub reports as the
/// current non-prerelease release (entries newer than it are marked
/// prerelease). `body` is converted from HTML to markdown.
pub fn parse_atom_releases(xml: &str, latest_stable: Option<&str>) -> Vec<GithubRelease> {
    let stable_ver = latest_stable.and_then(|t| {
        semver::Version::parse(t.trim().trim_start_matches('v')).ok()
    });
    let re_entry = Regex::new(r"(?s)<entry>(.*?)</entry>").unwrap();
    let re_link = Regex::new(r#"<link[^>]*rel="alternate"[^>]*href="([^"]+)""#).unwrap();
    let re_title = Regex::new(r"(?s)<title>(.*?)</title>").unwrap();
    let re_updated = Regex::new(r"<updated>([^<]+)</updated>").unwrap();
    let re_content = Regex::new(r#"(?s)<content[^>]*>(.*?)</content>"#).unwrap();

    let mut out = Vec::new();
    for caps in re_entry.captures_iter(xml) {
        let entry = &caps[1];
        let Some(link) = re_link
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
        else {
            continue;
        };
        let Some(tag) = link
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|t| !t.is_empty())
            .map(|t| t.to_string())
        else {
            continue;
        };
        let name = re_title
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| xml_unescape(m.as_str()))
            .unwrap_or_default();
        let updated = re_updated
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();
        let body_html = re_content
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| xml_unescape(m.as_str()))
            .unwrap_or_default();
        let mut body = html_to_markdown(&body_html);
        // GitHub release bodies usually start with `# <release name>`, which is
        // already shown as the card title: drop the duplicated heading.
        let h1 = format!("# {}", name);
        if !name.is_empty() && body.starts_with(&h1) {
            let rest = body[h1.len()..].trim_start_matches('\n');
            body = rest.trim_start().to_string();
        }
        let ver = semver::Version::parse(tag.trim_start_matches('v')).ok();
        let prerelease = match (&ver, &stable_ver) {
            (Some(v), Some(sv)) => v > sv,
            _ => false,
        };
        out.push(GithubRelease {
            tag,
            name,
            html_url: link,
            body,
            prerelease,
            published_at: updated,
        });
    }
    out
}

/// Extracts the `sha256:<hex>` digest GitHub publishes for an asset on the
/// release's expanded-assets page.
pub fn extract_digest_from_assets_page(html: &str, asset: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let needle = asset.to_ascii_lowercase();
    let start = lower.find(&needle)?;
    let tail = &lower[start..];
    let re = Regex::new(r"sha256:([0-9a-f]{64})").unwrap();
    re.captures(tail).map(|c| c[1].to_string())
}

fn expected_digest_web(tag: &str) -> Option<String> {
    let url = format!("{}/{}", RELEASES_EXPANDED, tag);
    let resp = http_quick().get(&url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let html = resp.text().ok()?;
    extract_digest_from_assets_page(&html, ASSET_NAME)
}

/// Release list for the Updates / About tabs (newest first, launcher versions
/// `vX.Y.Z` only; module/config releases are skipped). Uses the public Atom
/// feed plus the `/releases/latest` redirect, so it does not consume the
/// GitHub API rate limit.
pub fn fetch_releases() -> Result<Vec<GithubRelease>, String> {
    let latest_stable = latest_stable_tag_web();
    let resp = http_quick()
        .get(RELEASES_ATOM)
        .send()
        .map_err(|e| format!("network error: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let xml = resp.text().map_err(|e| e.to_string())?;
    let mut releases = parse_atom_releases(&xml, latest_stable.as_deref());
    releases.retain(|r| semver::Version::parse(r.tag.trim().trim_start_matches('v')).is_ok());
    if releases.is_empty() {
        return Err("no releases found".to_string());
    }
    Ok(releases)
}

/// Checks GitHub Releases for a newer launcher version and downloads its
/// `ArkamonBR.exe` asset into `<launcher_dir>/update/`. Returns
/// `(version, staged_path)`. Blocking: run on a background thread.
pub fn check_download_latest() -> Option<(String, PathBuf)> {
    let current = semver::Version::parse(LAUNCHER_VERSION).ok()?;
    let tag_raw = match latest_stable_tag_web() {
        Some(t) => t,
        None => {
            log::info!("Auto-update: web release check unavailable, falling back to the GitHub API.");
            latest_stable_tag_api()?
        }
    };
    let tag = tag_raw.trim().trim_start_matches('v').to_string();
    let latest = semver::Version::parse(&tag).ok()?;
    if latest <= current {
        return None;
    }
    let download_url = format!("{}/{}/{}", RELEASES_DOWNLOAD, tag_raw.trim(), ASSET_NAME);
    let digest = expected_digest_web(tag_raw.trim());
    let dir = update_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let part = dir.join(format!("{}.part", ASSET_NAME));
    let staged = dir.join(ASSET_NAME);
    log::info!("Auto-update: downloading v{} ({} / {}).", tag, REPO_WEB, tag_raw.trim());
    let mut r = match http().get(&download_url).send() {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            log::warn!("Auto-update: download HTTP {}", r.status());
            return None;
        }
        Err(e) => {
            log::warn!("Auto-update: download failed: {}", e);
            return None;
        }
    };
    {
        let mut f = std::fs::File::create(&part).ok()?;
        if let Err(e) = std::io::copy(&mut r, &mut f) {
            log::warn!("Auto-update: write failed: {}", e);
            let _ = std::fs::remove_file(&part);
            return None;
        }
        let _ = f.flush();
    }
    let len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len < 1_000_000 {
        log::warn!("Auto-update: downloaded file too small ({} bytes); aborting.", len);
        let _ = std::fs::remove_file(&part);
        return None;
    }
    match digest {
        Some(expected) => {
            if let Ok(bytes) = std::fs::read(&part) {
                use sha2::Digest as _;
                let got = hex::encode(sha2::Sha256::digest(&bytes));
                if !got.eq_ignore_ascii_case(&expected) {
                    log::warn!("Auto-update: sha256 mismatch ({} != {})", got, expected);
                    let _ = std::fs::remove_file(&part);
                    return None;
                }
            }
        }
        None => {
            log::warn!("Auto-update: no sha256 digest published; verifying file size only ({} bytes).", len);
        }
    }
    let _ = std::fs::remove_file(&staged);
    if std::fs::rename(&part, &staged).is_err() {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    log::info!("Auto-update: v{} downloaded to {}", tag, staged.display());
    Some((tag, staged))
}

/// Swaps the running executable with the downloaded one and starts the new
/// version. The running image can be renamed on Windows (freeing the path for
/// the new file); the leftover `.old` is removed on the next start.
pub fn apply_update(new_exe: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let old = old_exe_path(&exe);
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&exe, &old) {
        log::warn!("Auto-update: could not rename running exe: {}", e);
        return false;
    }
    if let Err(e) = std::fs::copy(new_exe, &exe) {
        log::warn!("Auto-update: could not place new exe: {}", e);
        let _ = std::fs::rename(&old, &exe);
        return false;
    }
    let _ = std::fs::remove_file(new_exe);
    let mut cmd = std::process::Command::new(&exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    // Let the restarted process take the single-instance lock while this one exits.
    crate::winops::release_single_instance();
    match cmd.spawn() {
        Ok(_) => {
            log::info!("Auto-update: restarted {}", exe.display());
            true
        }
        Err(e) => {
            log::warn!("Auto-update: failed to spawn new exe: {}", e);
            let _ = std::fs::remove_file(&exe);
            let _ = std::fs::rename(&old, &exe);
            crate::winops::acquire_single_instance();
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_tag_comes_from_redirect_url() {
        assert_eq!(
            tag_from_latest_url("https://github.com/PLNastalli/ArkamonBR/releases/tag/v2.2.28"),
            Some("v2.2.28".to_string())
        );
        assert_eq!(
            tag_from_latest_url("https://github.com/PLNastalli/ArkamonBR/releases/tag/mods-1.21.1/"),
            Some("mods-1.21.1".to_string())
        );
        assert_eq!(tag_from_latest_url("https://github.com/PLNastalli/ArkamonBR/releases"), None);
        assert_eq!(tag_from_latest_url("https://example.invalid/"), None);
    }

    #[test]
    fn atom_feed_is_parsed_into_markdown_releases() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Repository/1/v2.2.28</id>
    <updated>2026-12-24T04:15:51Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/PLNastalli/ArkamonBR/releases/tag/v2.2.28"/>
    <title>ArkamonBR Launcher v2.2.28</title>
    <content type="html">&lt;h1&gt;ArkamonBR Launcher v2.2.28&lt;/h1&gt;
&lt;p&gt;Native &lt;strong&gt;Rust + GPUI&lt;/strong&gt; launcher.&lt;/p&gt;
&lt;h2&gt;What&#39;s new in v2.2.28&lt;/h2&gt;
&lt;ul&gt;
&lt;li&gt;&lt;strong&gt;Discord&lt;/strong&gt;: helper &lt;code&gt;ArkamonBR.exe --discord-presence &amp;lt;json&amp;gt;&lt;/code&gt;&lt;/li&gt;
&lt;/ul&gt;
&lt;p&gt;Based on &lt;a href=&quot;https://github.com/dscalzi/HeliosLauncher&quot;&gt;Helios&lt;/a&gt;.&lt;/p&gt;</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1/mods-1.21.1</id>
    <updated>2026-12-24T03:00:10Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/PLNastalli/ArkamonBR/releases/tag/mods-1.21.1"/>
    <title>ArkamonBR Lobby 1.21.1 - mods</title>
    <content type="html">mods</content>
  </entry>
</feed>"#;
        let rels = parse_atom_releases(xml, Some("v2.2.28"));
        assert_eq!(rels.len(), 2);
        let r = &rels[0];
        assert_eq!(r.tag, "v2.2.28");
        assert_eq!(r.name, "ArkamonBR Launcher v2.2.28");
        assert_eq!(r.html_url, "https://github.com/PLNastalli/ArkamonBR/releases/tag/v2.2.28");
        assert_eq!(r.published_at, "2026-12-24T04:15:51Z");
        assert!(!r.prerelease);
        // The leading "# <release name>" duplicates the card title and is dropped.
        assert!(!r.body.contains("# ArkamonBR Launcher v2.2.28"), "{}", r.body);
        assert!(r.body.starts_with("Native **Rust + GPUI** launcher."), "{}", r.body);
        assert!(r.body.contains("## What's new in v2.2.28"), "{}", r.body);
        assert!(r.body.contains("- **Discord**: helper `ArkamonBR.exe --discord-presence <json>`"), "{}", r.body);
        assert!(r.body.contains("[Helios](https://github.com/dscalzi/HeliosLauncher)"), "{}", r.body);
        // The module-only release is parsed too (fetch_releases filters it out later).
        assert_eq!(rels[1].tag, "mods-1.21.1");
        // Newer than the stable tag => prerelease.
        let rels2 = parse_atom_releases(xml, Some("v2.2.27"));
        assert!(rels2[0].prerelease);
        assert!(!rels2[1].prerelease);
    }

    #[test]
    fn digest_is_extracted_from_expanded_assets_page() {
        let html = r#"
  <div>
    <a href="/PLNastalli/ArkamonBR/releases/download/v2.2.28/ArkamonBR.exe" rel="nofollow" data-turbo="false" class="wb-break-all">
      <span class="text-bold">ArkamonBR.exe</span>
    </a>
    <span data-view-component="true" class="Truncate-text">sha256:98f51a1e07e37f15d7447135f51640f336ad929b1d995d3b86e994c7bc716497</span>
  </div>"#;
        assert_eq!(
            extract_digest_from_assets_page(html, ASSET_NAME).as_deref(),
            Some("98f51a1e07e37f15d7447135f51640f336ad929b1d995d3b86e994c7bc716497")
        );
        assert_eq!(extract_digest_from_assets_page("<html>nothing</html>", ASSET_NAME), None);
        assert_eq!(extract_digest_from_assets_page(html, "Other.exe"), None);
    }

    #[test]
    fn entity_decoding_handles_xml_and_html_entities() {
        assert_eq!(xml_unescape("&lt;h1&gt;What&#39;s &amp; more&lt;/h1&gt;"), "<h1>What's & more</h1>");
        assert_eq!(xml_unescape("&#x27;x&#x27;"), "'x'");
        assert_eq!(xml_unescape("no entities & unknown &amp; ok"), "no entities & unknown & ok");
        // html_to_markdown decodes HTML entities once: &lt; -> "<", &amp;lt; -> "&lt;".
        assert_eq!(html_to_markdown("<p>a &lt; b</p>"), "a < b");
        assert_eq!(html_to_markdown("<p>a &amp;lt; b</p>"), "a &lt; b");
    }
}