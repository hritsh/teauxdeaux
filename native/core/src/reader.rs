//! Turning a pasted ChatGPT answer (or any .md) into a document that reads offline.
//!
//! Copying the *rendered* page destroys Mermaid sources: what lands on the clipboard is
//! the diagram's stylesheet and its labels run together. Nothing can bring the diagram
//! back from that, so the import says so where it happened. The Copy button keeps it.

use crate::{model::Item, store::{Store, data_dir, new_id, now_ms}};
use anyhow::{Result, bail};
use regex::{Captures, Regex};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{io::Read, path::{Path, PathBuf}, sync::LazyLock};

macro_rules! re {
    ($name:ident, $src:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($src).unwrap());
    };
}
re!(CITE, r"\u{e200}[^\u{e201}]*\u{e201}|[\u{e200}-\u{e206}]|【[^】]{0,40}†[^】]{0,80}】");
re!(IMG, r#"!\[([^\]]*)\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)"#);
re!(DISPLAY_MATH, r"(?s)\\\[(.+?)\\\]");
re!(INLINE_MATH, r"\\\((.+?)\\\)");

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Cleaned {
    pub text: String,
    pub lost_diagrams: usize,
}

pub fn clean(src: &str) -> Cleaned {
    let mut out: Vec<String> = vec![];
    let mut lost = 0;
    let mut fence: Option<String> = None;
    let src = src.replace("\r\n", "\n");
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        if let Some(f) = &fence {
            if t.starts_with(f.as_str()) && t.trim_matches(f.chars().next().unwrap()).trim().is_empty() {
                fence = None;
            }
            out.push(line.into());
            i += 1;
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(t.chars().take_while(|c| *c == t.chars().next().unwrap()).collect());
            out.push(line.into());
            i += 1;
            continue;
        }
        if t.contains("mermaid-_r_") && t.contains("{font-family") {
            lost += 1;
            let labels = labels(t.rsplit('}').next().unwrap_or(""));
            out.push(String::new());
            out.push(format!("> [!lost]\n> A diagram was here. Copying the page drops its source; use ChatGPT's Copy button to keep it.{}", if labels.is_empty() { String::new() } else { format!("\n> Its labels: {labels}") }));
            out.push(String::new());
            i += 1;
            continue;
        }
        // A copied table arrives as tab-separated lines.
        let cells = line.matches('\t').count();
        if cells > 0 && !t.is_empty() && !line.starts_with('\t') {
            let end = (i..lines.len()).find(|j| lines[*j].matches('\t').count() != cells).unwrap_or(lines.len());
            if end - i >= 2 {
                out.push(String::new());
                for (n, l) in lines[i..end].iter().enumerate() {
                    out.push(format!("| {} |", l.split('\t').map(|c| c.trim().replace('|', "\\|")).collect::<Vec<_>>().join(" | ")));
                    if n == 0 {
                        out.push(format!("|{}", " --- |".repeat(cells + 1)));
                    }
                }
                out.push(String::new());
                i = end;
                continue;
            }
        }
        let l = CITE.replace_all(line, "");
        out.push(INLINE_MATH.replace_all(&l, |c: &Captures| format!("${}$", c[1].trim())).into_owned());
        i += 1;
    }
    let text = out.join("\n");
    let text = outside_code(&text, |t| DISPLAY_MATH.replace_all(t, |c: &Captures| format!("$$\n{}\n$$", c[1].trim())).into_owned());
    Cleaned { text: text.trim().to_string(), lost_diagrams: lost }
}

/// Apply `f` to the parts of a document that are not fenced code.
fn outside_code(text: &str, f: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut code = false;
    let mut buf = String::new();
    for l in text.split_inclusive('\n') {
        let edge = l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~");
        if edge && !code {
            out.push_str(&f(&std::mem::take(&mut buf)));
        }
        if code || edge { out.push_str(l) } else { buf.push_str(l) }
        if edge {
            code = !code;
        }
    }
    out.push_str(&f(&buf));
    out
}

/// "Homelab Git repositoryObsidian vault" → "Homelab Git repository · Obsidian vault"
fn labels(s: &str) -> String {
    let mut out = String::new();
    let mut prev = ' ';
    for c in s.trim().chars() {
        if c.is_uppercase() && prev.is_lowercase() {
            out.push_str(" · ");
        }
        out.push(c);
        prev = c;
    }
    out
}

pub fn from_html(html: &str) -> Result<String> {
    let conv = htmd::HtmlToMarkdown::builder().skip_tags(vec!["script", "style", "svg", "button", "nav", "iframe"]).build();
    Ok(conv.convert(html)?)
}

/// The clipboard as Markdown. Plain text wins when it already is Markdown (the Copy button);
/// a copied page is better read from its HTML, which still has tables, code and images.
#[cfg(target_os = "macos")]
pub fn clipboard() -> Result<String> {
    use std::process::Command;
    let text = String::from_utf8_lossy(&Command::new("pbpaste").env("LC_ALL", "en_US.UTF-8").output()?.stdout).into_owned();
    if text.contains("```") || text.lines().any(|l| l.starts_with("# ") || l.starts_with("## ") || l.starts_with("| ")) {
        return Ok(text);
    }
    // AppleScript prints rich data as «data HTML3C68…».
    let raw = Command::new("osascript").args(["-e", "the clipboard as «class HTML»"]).output()?.stdout;
    let raw = String::from_utf8_lossy(&raw);
    if let Some(hex) = raw.split("HTML").nth(1).map(|h| h.trim_end().trim_end_matches('»')) {
        let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
        let md = from_html(&String::from_utf8_lossy(&bytes))?;
        if md.trim().len() * 2 > text.trim().len() {
            return Ok(md);
        }
    }
    Ok(text)
}

pub fn title_of(md: &str) -> String {
    let line = md
        .lines()
        .find(|l| l.starts_with('#'))
        .or_else(|| md.lines().find(|l| !l.trim().is_empty() && !l.starts_with(['|', '>', '!', '`', '$'])))
        .unwrap_or("Untitled");
    let t: String = line.trim_start_matches(['#', '-', '*', ' ']).replace(['*', '`'], "");
    let short: String = t.chars().take(90).collect();
    if short.len() < t.len() { format!("{}…", short.trim_end()) } else { short }
}

pub fn words(md: &str) -> usize {
    md.split_whitespace().count()
}

// ---- images -------------------------------------------------------------------------

pub fn blob_dir() -> PathBuf {
    data_dir().join("images")
}

/// The file kind from its bytes. Names and headers lie; anything else is refused.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// Pictures as small as they can be without looking worse: at most 2400 points on the long
/// side, WebP at high quality. GIFs (they move) and anything that would grow are left alone.
pub fn shrink(bytes: &[u8]) -> Vec<u8> {
    if !matches!(sniff(bytes), Some("png" | "jpg")) || bytes.len() < 60_000 {
        return bytes.into();
    }
    let Ok(img) = image::load_from_memory(bytes) else { return bytes.into() };
    let img = if img.width().max(img.height()) > 2400 { img.resize(2400, 2400, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let out = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height()).encode(86.).to_vec();
    if out.is_empty() || out.len() >= bytes.len() { bytes.into() } else { out }
}

/// Store image bytes under their hash. Same picture twice costs nothing.
pub fn save_blob(bytes: &[u8]) -> Result<String> {
    let Some(ext) = sniff(bytes) else { bail!("not a PNG, JPEG, GIF or WebP") };
    let name = format!("{}.{ext}", Sha256::digest(bytes).iter().take(16).map(|b| format!("{b:02x}")).collect::<String>());
    let dir = blob_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(&name);
    if !path.exists() {
        let tmp = dir.join(format!(".{name}.{}", new_id()));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, path)?;
    }
    Ok(name)
}

pub fn valid_blob(name: &str) -> bool {
    name.split_once('.').is_some_and(|(h, e)| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()) && ["png", "jpg", "gif", "webp"].contains(&e))
}

const MAX_IMAGE: u64 = 25 << 20;

fn fetch(url: &str) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(20)).redirects(4).build();
    let mut buf = vec![];
    agent.get(url).call()?.into_reader().take(MAX_IMAGE + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_IMAGE {
        bail!("image is over 25 MB");
    }
    Ok(buf)
}

/// Copy every picture the document points at next to it, while the links still work.
/// ChatGPT image links expire, so this only helps at import time.
pub fn localise(md: &str, base: Option<&Path>) -> (String, usize) {
    let mut missing = 0;
    let out = outside_code(md, |t| {
        let mut out = String::new();
        let mut last = 0;
        for c in IMG.captures_iter(t) {
            let m = c.get(0).unwrap();
            out.push_str(&t[last..m.start()]);
            last = m.end();
            let src = &c[2];
            let got = if valid_blob(src) {
                Ok(src.to_string())
            } else if src.starts_with("https://") {
                fetch(src).and_then(|b| save_blob(&b))
            } else if let Some(f) = base.map(|b| b.join(src)).filter(|f| f.is_file()) {
                std::fs::read(f).map_err(Into::into).and_then(|b| save_blob(&b))
            } else {
                Err(anyhow::anyhow!("no such image"))
            };
            match got {
                Ok(name) => out.push_str(&format!("![{}]({name})", &c[1])),
                Err(_) => out.push_str(&format!("[image not saved: {}]({src})", if c[1].is_empty() { "no description" } else { &c[1] })),
            }
        }
        out.push_str(&t[last..]);
        out
    });
    missing += out.matches("[image not saved: ").count();
    (out, missing)
}

#[derive(Debug)]
pub struct Imported {
    pub id: String,
    pub title: String,
    pub words: usize,
    pub lost_diagrams: usize,
    pub missing_images: usize,
}

/// Clean, localise and shelve a document for reading later.
pub fn import(s: &mut Store, md: &str, title: Option<&str>, base: Option<&Path>, url: Option<&str>) -> Result<Imported> {
    let c = clean(md);
    if c.text.is_empty() {
        bail!("nothing to import");
    }
    let (body, missing_images) = localise(&c.text, base);
    let title = title.map(String::from).unwrap_or_else(|| title_of(&body));
    let id = new_id();
    let now = now_ms();
    s.batch("import", |s| {
        s.write("item", &id, &[
            ("kind", json!("doc")), ("title", json!(title)), ("body", json!(body)), ("status", json!("open")), ("source", json!("import")),
            ("source_url", json!(url)), ("created_at", json!(now)), ("updated_at", json!(now)),
        ])
    })?;
    Ok(Imported { id, title, words: words(&body), lost_diagrams: c.lost_diagrams, missing_images })
}

/// One document as portable Markdown with frontmatter, for the vault or another agent.
pub fn export(i: &Item) -> String {
    let date = |ms: i64| chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let mut fm = format!("---\ntitle: {}\nkind: {}\ncreated: {}\nid: {}\n", serde_json::to_string(&i.title).unwrap(), i.kind, date(i.created_at), i.id);
    if let Some(u) = &i.source_url {
        fm.push_str(&format!("source: {u}\n"));
    }
    format!("{fm}---\n\n{}\n", i.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_copy_with_a_dead_diagram() {
        let src = "Intro\n#chatgpt-mermaid-_r_i8v_{font-family:x;fill:red;}@keyframes a{from{b:c}}#chatgpt-mermaid-_r_i8v_ :root{--m:x;}Homelab Git repositoryObsidian vault\nInformation\tWhere\nMachines\tMACHINES.md\nSecrets | keys\tVault\nafter";
        let c = clean(src);
        assert_eq!(c.lost_diagrams, 1);
        assert!(!c.text.contains("font-family"));
        assert!(c.text.contains("Homelab Git repository · Obsidian vault"));
        assert!(c.text.contains("| Information | Where |\n| --- | --- |\n| Machines | MACHINES.md |\n| Secrets \\| keys | Vault |\n\nafter"));
    }

    #[test]
    fn code_is_left_alone_and_math_is_normalised() {
        let src = "a \\(x^2\\) b\n\\[\n\\int x\n\\]\n```mermaid\ngraph TD; A-->B\n```\n```sh\necho '\\(no\\)'\ta\tb\n![x](y)\n```";
        let c = clean(src).text;
        assert!(c.contains("a $x^2$ b\n$$\n\\int x\n$$"));
        assert!(c.contains("```mermaid\ngraph TD; A-->B\n```"));
        assert!(c.contains("echo '\\(no\\)'\ta\tb"));
        assert!(localise(&c, None).0.contains("![x](y)"), "image syntax inside code is text");
    }

    #[test]
    fn citations_go_and_unsaved_images_are_named() {
        assert_eq!(clean("fact \u{e200}cite\u{e202}turn0search1\u{e201}. more").text, "fact . more");
        let (t, n) = localise("see ![chart](sandbox:/mnt/data/c.png)", None);
        assert_eq!((t.as_str(), n), ("see [image not saved: chart](sandbox:/mnt/data/c.png)", 1));
    }

    #[test]
    fn html_scripts_do_not_survive() {
        let md = from_html("<h2>T</h2><script>alert(1)</script><p>a <b>b</b></p><table><tr><th>x</th></tr><tr><td>1</td></tr></table>").unwrap();
        assert!(md.contains("## T") && md.contains("**b**") && !md.contains("alert"));
    }

    #[test]
    fn big_pictures_shrink_and_small_ones_are_left_alone() {
        let img = image::RgbImage::from_fn(3000, 1200, |x, y| image::Rgb([(x * 7 % 251) as u8, (y * 13 % 241) as u8, ((x * y) % 239) as u8]));
        let mut png = std::io::Cursor::new(vec![]);
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let out = shrink(png.get_ref());
        assert_eq!(sniff(&out), Some("webp"));
        assert!(out.len() < png.get_ref().len());
        assert_eq!(image::load_from_memory(&out).unwrap().width(), 2400);
        assert_eq!(shrink(&[0xff, 0xd8, 0xff, 1]), [0xff, 0xd8, 0xff, 1]);
    }

    #[test]
    fn blob_names_cannot_escape() {
        assert!(!valid_blob("../../etc/passwd") && !valid_blob("a.png"));
        assert!(valid_blob("0123456789abcdef0123456789abcdef.png"));
        assert!(sniff(b"<svg onload=x>").is_none());
    }
}
