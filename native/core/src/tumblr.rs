//! A read-only copy of a Tumblr blog's public posts, as Markdown in the vault. New posts are
//! added; nothing here is ever sent to Tumblr, and a copy you edit or delete stays that way.

use crate::{store::data_dir, vault::{Saved, Vault, clean_name}};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, io::Read, time::Duration};

pub const FOLDER: &str = "Library/Tumblr";
const SERVICE: &str = "bedroq-tumblr";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub blog: String,
    /// Post id to where it was written.
    pub posts: BTreeMap<String, String>,
    /// All the old ones are in.
    pub whole: bool,
    pub at: i64,
}

impl State {
    fn path() -> std::path::PathBuf {
        data_dir().join("tumblr.json")
    }
    pub fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn save(&self) -> Result<()> {
        Ok(std::fs::write(Self::path(), serde_json::to_vec_pretty(self)?)?)
    }
}

fn key() -> Result<String> {
    let o = std::process::Command::new("/usr/bin/security").args(["find-generic-password", "-s", SERVICE, "-w"]).output()?;
    let k = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if k.is_empty() { bail!("no Tumblr key in the Keychain; `tdx tumblr <blog>` with the key on stdin sets it") }
    Ok(k)
}

/// The key goes to the Keychain, the blog's name beside the database.
pub fn setup(blog: &str, key: &str) -> Result<()> {
    let blog = blog.trim().trim_start_matches("https://").trim_start_matches("www.tumblr.com/").trim_end_matches('/');
    let blog = blog.trim_start_matches('@');
    if blog.is_empty() || !blog.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
        bail!("that is not a blog's name");
    }
    let blog = if blog.contains('.') { blog.to_string() } else { format!("{blog}.tumblr.com") };
    if !key.trim().bytes().all(|b| b.is_ascii_alphanumeric()) {
        bail!("that is not a Tumblr consumer key");
    }
    page(&blog, key.trim(), None).context("Tumblr did not accept that")?;
    // `-i` reads the command from stdin, so the key is never in a process list.
    let mut c = std::process::Command::new("/usr/bin/security").arg("-i").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn()?;
    std::io::Write::write_all(c.stdin.as_mut().unwrap(), format!("add-generic-password -U -s {SERVICE} -a {blog} -w {}\n", key.trim()).as_bytes())?;
    drop(c.stdin.take());
    if !c.wait()?.success() {
        bail!("the Keychain would not take it");
    }
    State { blog, ..Default::default() }.save()
}

fn page(blog: &str, key: &str, before: Option<i64>) -> Result<Vec<Value>> {
    let mut r = ureq::get(&format!("https://api.tumblr.com/v2/blog/{blog}/posts")).timeout(Duration::from_secs(20)).query("api_key", key).query("npf", "true").query("limit", "20");
    if let Some(b) = before {
        r = r.query("before", &b.to_string());
    }
    let v: Value = match r.call() {
        Ok(r) => r.into_json()?,
        Err(ureq::Error::Status(401, _)) => bail!("Tumblr refused the key"),
        Err(ureq::Error::Status(404, _)) => bail!("there is no public blog called {blog}"),
        Err(ureq::Error::Status(429, _)) => bail!("Tumblr asked to slow down; it will carry on next time"),
        Err(ureq::Error::Status(n, _)) => bail!("Tumblr answered {n}"),
        // The address holds the key, so the error's own words are not repeated.
        Err(_) => bail!("Tumblr could not be reached"),
    };
    Ok(v["response"]["posts"].as_array().cloned().unwrap_or_default())
}

/// Bring in what is new. Returns how many posts.
pub fn sync(v: &Vault) -> Result<usize> {
    let mut s = State::load();
    if s.blog.is_empty() {
        bail!("no blog is set; `tdx tumblr <blog>` with the key on stdin sets it");
    }
    let key = key()?;
    let (mut before, mut n) = (None, 0);
    loop {
        let posts = page(&s.blog, &key, before)?;
        let Some(last) = posts.last().and_then(|p| p["timestamp"].as_i64()) else {
            s.whole = true;
            break;
        };
        let mut fresh = 0;
        for p in &posts {
            let id = p["id_string"].as_str().unwrap_or_default().to_string();
            if id.is_empty() || s.posts.contains_key(&id) {
                continue;
            }
            fresh += 1;
            let at = write(v, p)?;
            s.posts.insert(id, at);
            n += 1;
            s.save()?;
        }
        if (fresh == 0 && s.whole) || before == Some(last) {
            break;
        }
        before = Some(last);
        std::thread::sleep(Duration::from_millis(300));
    }
    s.at = crate::store::now_ms();
    s.save()?;
    Ok(n)
}

fn write(v: &Vault, p: &Value) -> Result<String> {
    let (title, body) = markdown(p, &mut |url, id, n| picture(v, url, id, n));
    let day = chrono::DateTime::from_timestamp(p["timestamp"].as_i64().unwrap_or(0), 0).unwrap_or_default().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string();
    let tags: Vec<String> = p["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(|t| format!("\"{}\"", t.replace(['"', '\\'], ""))).collect();
    let text = format!("---\ntumblr: {}\ndate: {day}\nurl: {}\ntags: [{}]\nagents: no\n---\n{body}\n", p["id_string"].as_str().unwrap_or(""), p["post_url"].as_str().unwrap_or(""), tags.join(", "));
    let to = v.fresh(&format!("{FOLDER}/{}", &day[..4]), &format!("{day} {}", clean_name(&title)), "md");
    match v.write(&to, &text, None)? {
        Saved::Ok(_) => Ok(to),
        Saved::Changed(_) => bail!("{to} is in the way"),
    }
}

/// Pictures come from Tumblr's own servers only, shrunk like any other.
fn picture(v: &Vault, url: &str, id: &str, n: usize) -> Option<String> {
    let host = url.strip_prefix("https://")?.split('/').next()?;
    if !(host == "tumblr.com" || host.ends_with(".tumblr.com")) {
        return None;
    }
    let mut b = vec![];
    ureq::get(url).timeout(Duration::from_secs(30)).call().ok()?.into_reader().take(30 << 20).read_to_end(&mut b).ok()?;
    let small = crate::reader::shrink(&b);
    let ext = crate::reader::sniff(&small)?;
    let to = format!("attachments/tumblr/{id}-{n}.{ext}");
    let at = v.at(&to).ok()?;
    std::fs::create_dir_all(at.parent()?).ok()?;
    std::fs::write(at, small).ok()?;
    Some(to)
}

/// A post's title and its Markdown. `get` fetches a picture and says where it put it.
fn markdown(p: &Value, get: &mut dyn FnMut(&str, &str, usize) -> Option<String>) -> (String, String) {
    let id = p["id_string"].as_str().unwrap_or("0");
    let mut n = 0;
    let mut out = String::new();
    for t in p["trail"].as_array().into_iter().flatten() {
        let who = t["blog"]["name"].as_str().or(t["broken_blog_name"].as_str()).unwrap_or("someone");
        let b = blocks(&t["content"], id, &mut n, get);
        out += &format!("> **{who}**\n>\n{}\n\n", b.lines().map(|l| format!("> {l}").trim_end().to_string()).collect::<Vec<_>>().join("\n"));
    }
    let own = blocks(&p["content"], id, &mut n, get);
    out += &own;
    let first = own.lines().chain(out.lines()).map(|l| l.trim_start_matches(['#', '>', '*', '-', ' '])).find(|l| !l.is_empty() && !l.starts_with("![")).unwrap_or("");
    let plain: String = first.replace(['*', '~', '`', '[', ']'], "").split("(http").next().unwrap_or("").chars().take(60).collect();
    let title = if plain.trim().is_empty() { p["slug"].as_str().filter(|s| !s.is_empty()).map(|s| s.replace('-', " ")).unwrap_or("Picture".into()) } else { plain.trim().to_string() };
    (title, out.trim().to_string())
}

fn blocks(v: &Value, id: &str, n: &mut usize, get: &mut dyn FnMut(&str, &str, usize) -> Option<String>) -> String {
    let mut out: Vec<String> = vec![];
    let mut listed = false;
    for b in v.as_array().into_iter().flatten() {
        let s = |k: &str| b[k].as_str().unwrap_or("");
        let mut item = false;
        let md = match s("type") {
            "text" => {
                let t = marks(s("text"), &b["formatting"]);
                match s("subtype") {
                    "heading1" => format!("# {t}"),
                    "heading2" => format!("## {t}"),
                    "quote" | "indented" => t.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"),
                    k @ ("ordered-list-item" | "unordered-list-item") => {
                        item = true;
                        format!("{}{} {t}", "    ".repeat(b["indent_level"].as_u64().unwrap_or(0).min(6) as usize), if k.starts_with('o') { "1." } else { "-" })
                    }
                    "chat" => format!("```\n{}\n```", s("text")),
                    // A single line break in a post is a line break.
                    _ => t.replace('\n', "  \n"),
                }
            }
            "image" => {
                let best = b["media"].as_array().and_then(|m| m.iter().filter(|x| x["url"].is_string()).min_by_key(|x| (x["width"].as_i64().unwrap_or(0) - 1280).abs()));
                *n += 1;
                match best.and_then(|m| get(m["url"].as_str()?, id, *n)) {
                    Some(at) => match s("alt_text").replace(['[', ']', '|', '\n'], " ").trim() {
                        "" => format!("![[{at}]]"),
                        alt => format!("![[{at}|{alt}]]"),
                    },
                    None => best.and_then(|m| m["url"].as_str()).map(|u| format!("[picture]({u})")).unwrap_or_default(),
                }
            }
            "link" => format!("[{}]({})\n{}", if s("title").is_empty() { s("url") } else { s("title") }, s("url"), s("description")),
            k @ ("video" | "audio") => {
                let u = if s("url").is_empty() { b["media"]["url"].as_str().unwrap_or("") } else { s("url") };
                format!("[{}]({u})", if s("title").is_empty() { k } else { s("title") })
            }
            "poll" => format!("**{}**\n{}", s("question"), b["answers"].as_array().into_iter().flatten().filter_map(|a| a["answer_text"].as_str()).map(|a| format!("- {a}")).collect::<Vec<_>>().join("\n")),
            _ => continue,
        };
        // One list is one list.
        match out.last_mut() {
            Some(l) if item && listed => *l += &format!("\n{md}"),
            _ => out.push(md.trim_end().into()),
        }
        listed = item;
    }
    out.retain(|b| !b.is_empty());
    out.join("\n\n")
}

/// Tumblr counts in characters, and its ranges may cross each other.
fn marks(text: &str, f: &Value) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut cuts: Vec<Vec<String>> = vec![vec![]; c.len() + 1];
    let mut ends: Vec<Vec<String>> = vec![vec![]; c.len() + 1];
    for x in f.as_array().into_iter().flatten() {
        let (Some(mut a), Some(mut b)) = (x["start"].as_u64().map(|n| n as usize), x["end"].as_u64().map(|n| n as usize)) else { continue };
        b = b.min(c.len());
        // `** bold**` is not bold.
        while a < b && c[a].is_whitespace() {
            a += 1;
        }
        while b > a && c[b - 1].is_whitespace() {
            b -= 1;
        }
        if a >= b {
            continue;
        }
        let (open, close) = match x["type"].as_str() {
            Some("bold") => ("**".into(), "**".into()),
            Some("italic") => ("*".into(), "*".into()),
            Some("strikethrough") => ("~~".into(), "~~".into()),
            Some("link") => ("[".to_string(), format!("]({})", x["url"].as_str().unwrap_or(""))),
            Some("mention") => ("[".to_string(), format!("]({})", x["blog"]["url"].as_str().unwrap_or(""))),
            _ => continue,
        };
        cuts[a].push(open);
        ends[b].insert(0, close);
    }
    let mut out = String::new();
    for i in 0..=c.len() {
        out.extend(ends[i].iter().map(String::as_str));
        out.extend(cuts[i].iter().map(String::as_str));
        if let Some(c) = c.get(i) {
            out.push(*c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_post_becomes_markdown() {
        let p = json!({"id_string": "7", "slug": "a-day", "trail": [{"blog": {"name": "moth"}, "content": [{"type": "text", "text": "first"}]}], "content": [
            {"type": "text", "subtype": "heading1", "text": "A day"},
            {"type": "text", "text": "é bold link", "formatting": [{"start": 2, "end": 7, "type": "bold"}, {"start": 7, "end": 11, "type": "link", "url": "https://a.b"}]},
            {"type": "text", "subtype": "unordered-list-item", "text": "one"}, {"type": "text", "subtype": "unordered-list-item", "text": "two"},
            {"type": "image", "alt_text": "sky", "media": [{"url": "https://64.media.tumblr.com/big.jpg", "width": 4000}, {"url": "https://64.media.tumblr.com/ok.jpg", "width": 1280}]},
            {"type": "poll", "question": "Q", "answers": [{"answer_text": "A"}]}]});
        let mut asked = vec![];
        let (t, md) = markdown(&p, &mut |u, id, n| { asked.push(u.to_string()); Some(format!("attachments/tumblr/{id}-{n}.jpg")) });
        assert_eq!(t, "A day");
        assert_eq!(md, "> **moth**\n>\n> first\n\n# A day\n\né **bold** [link](https://a.b)\n\n- one\n- two\n\n![[attachments/tumblr/7-1.jpg|sky]]\n\n**Q**\n- A");
        assert_eq!(asked, ["https://64.media.tumblr.com/ok.jpg"]);
    }

    #[test]
    fn a_picture_alone_is_named_after_its_link() {
        let p = json!({"id_string": "7", "slug": "blue-hour", "content": [{"type": "image", "media": [{"url": "https://x.tumblr.com/a.jpg", "width": 1}]}]});
        assert_eq!(markdown(&p, &mut |_, _, _| Some("a.jpg".into())).0, "blue hour");
        assert_eq!(marks("ab", &json!([{"start": 0, "end": 99, "type": "italic"}, {"start": 5, "end": 2, "type": "bold"}])), "*ab*");
    }
}
