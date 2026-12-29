//! A read-only copy of a Tumblr blog in the Vault, encrypted like everything there. New posts
//! come in, edited ones are updated and keep what they said before. Nothing is ever sent to
//! Tumblr but the request to read.

use crate::{safe::{Entry, Safe}, store::{Store, now_ms}};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::{BTreeSet, HashMap}, io::Read, time::Duration};

const SERVICE: &str = "bedroq-tumblr";
/// Where the browser comes back to after signing in. Tumblr must have been told this address.
const PORT: u16 = 7880;

/// What signs a request: the app's key, and for a private blog a token that lasts one sync.
struct Pass {
    key: String,
    token: Option<String>,
}

/// The blog, the app's key, and for a private blog its secret and the refresh token. All of it
/// lives in the Keychain, the name too: a private blog's name is private.
fn stored() -> Result<Vec<String>> {
    // A copy with made-up data must never pull the real blog into it.
    if std::env::var_os("TDX_DIR").is_some() {
        bail!("no blog in a test copy");
    }
    let o = std::process::Command::new("/usr/bin/security").args(["find-generic-password", "-s", SERVICE, "-w"]).output()?;
    let v: Vec<String> = String::from_utf8_lossy(&o.stdout).trim().split('|').map(String::from).collect();
    if v.len() < 2 {
        bail!("no blog is set up; in a terminal: bedroq tumblr <blog>, with the key on stdin");
    }
    Ok(v)
}

fn keep(v: &[&str]) -> Result<()> {
    if v.iter().any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_graphic() && b != b'|' && b != b'"' && b != b'\\' && b != b'\'')) {
        bail!("that is not a Tumblr key");
    }
    // `-i` reads the command from stdin, so nothing secret is ever in a process list.
    let mut c = std::process::Command::new("/usr/bin/security").arg("-i").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn()?;
    std::io::Write::write_all(c.stdin.as_mut().unwrap(), format!("add-generic-password -U -s {SERVICE} -a bedroq -w \"{}\"\n", v.join("|")).as_bytes())?;
    drop(c.stdin.take());
    if !c.wait()?.success() || stored()?.join("|") != v.join("|") {
        bail!("the Keychain would not take it");
    }
    Ok(())
}

/// Swap a code or an old refresh token for a new pair, and keep the new one.
fn token(blog: &str, key: &str, secret: &str, with: &[(&str, &str)]) -> Result<String> {
    let mut f = vec![("client_id", key), ("client_secret", secret)];
    f.extend(with);
    let v: Value = match ureq::post("https://api.tumblr.com/v2/oauth2/token").timeout(Duration::from_secs(20)).send_form(&f) {
        Ok(r) => r.into_json()?,
        Err(ureq::Error::Status(n, _)) => bail!("Tumblr would not sign in ({n}); sign in again"),
        Err(_) => bail!("Tumblr could not be reached"),
    };
    let (Some(a), Some(r)) = (v["access_token"].as_str(), v["refresh_token"].as_str()) else { bail!("Tumblr signed in without a lasting token") };
    keep(&[blog, key, secret, r])?;
    Ok(a.into())
}

fn pass() -> Result<(String, Pass)> {
    let v = stored()?;
    let token = match &v[..] {
        [b, k, s, r] => Some(token(b, k, s, &[("grant_type", "refresh_token"), ("refresh_token", r)])?),
        _ => None,
    };
    Ok((v[0].clone(), Pass { key: v[1].clone(), token }))
}

pub fn ready() -> bool {
    stored().is_ok()
}

/// Name the blog and keep the key. A private blog also needs the secret and signing in.
pub fn setup(blog: &str, key: &str, secret: Option<&str>) -> Result<()> {
    let blog = blog.trim().trim_start_matches("https://").trim_start_matches("www.tumblr.com/").trim_end_matches('/');
    let blog = blog.trim_start_matches('@');
    if blog.is_empty() || !blog.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
        bail!("that is not a blog's name");
    }
    let blog = if blog.contains('.') { blog.to_string() } else { format!("{blog}.tumblr.com") };
    let token = secret.map(|x| consent(&blog, key, x)).transpose()?;
    let signed = token.is_some();
    page(&blog, &Pass { key: key.into(), token }, None).context("Tumblr did not accept that")?;
    if !signed {
        keep(&[&blog, key])?;
    }
    Ok(())
}

/// Sign in again with the key and secret already kept.
pub fn sign_in() -> Result<()> {
    match &stored()?[..] {
        [b, k, s, _] => consent(b, k, s).map(|_| ()),
        _ => bail!("only the public key is kept; set the blog up again with its secret"),
    }
}

/// Tumblr's own page asks for permission to read, then sends the browser back here.
fn consent(blog: &str, key: &str, secret: &str) -> Result<String> {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind(("127.0.0.1", PORT)).context("something else is using the port for signing in")?;
    l.set_nonblocking(true)?;
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = format!("https://www.tumblr.com/oauth2/authorize?client_id={key}&response_type=code&scope=basic%20offline_access&state={state}&redirect_uri=http%3A%2F%2Flocalhost%3A{PORT}%2Ftumblr");
    std::process::Command::new("/usr/bin/open").arg(&url).status()?;
    let until = std::time::Instant::now() + Duration::from_secs(300);
    while std::time::Instant::now() < until {
        let Ok((mut c, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        c.set_nonblocking(false)?;
        c.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut line = String::new();
        if BufReader::new(&c).take(8192).read_line(&mut line).is_err() {
            continue;
        }
        let q = line.split_whitespace().nth(1).and_then(|p| p.strip_prefix("/tumblr?")).unwrap_or("").to_string();
        let get = |k: &str| q.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == k).map(|p| p.1.split(['#', '&']).next().unwrap_or("").to_string());
        let mine = get("state").as_deref() == Some(&state);
        let say = if mine && get("code").is_some() { "Signed in. You can close this tab and go back to bedroq." } else { "That did not work. Go back to bedroq and try again." };
        write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<body style='font:20px monospace;padding:3em'>{say}").ok();
        // Anything else that knocks (a favicon, another page) is not the answer.
        if !mine {
            continue;
        }
        let Some(code) = get("code") else { bail!("Tumblr was not given permission") };
        let back = format!("http://localhost:{PORT}/tumblr");
        return token(blog, key, secret, &[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &back)]);
    }
    bail!("nobody signed in within five minutes")
}

fn page(blog: &str, p: &Pass, before: Option<i64>) -> Result<Vec<Value>> {
    let mut r = ureq::get(&format!("https://api.tumblr.com/v2/blog/{blog}/posts")).timeout(Duration::from_secs(20)).query("api_key", &p.key).query("npf", "true").query("limit", "20");
    if let Some(t) = &p.token {
        r = r.set("Authorization", &format!("Bearer {t}"));
    }
    if let Some(b) = before {
        r = r.query("before", &b.to_string());
    }
    let v: Value = match r.call() {
        Ok(r) => r.into_json()?,
        Err(ureq::Error::Status(401, _)) => bail!("Tumblr refused the key"),
        Err(ureq::Error::Status(403, _)) if p.token.is_none() => bail!("that blog is private, so it needs the app's secret and signing in too"),
        Err(ureq::Error::Status(403, _)) => bail!("the account that signed in may not read {blog}"),
        Err(ureq::Error::Status(404, _)) => bail!("there is no blog called {blog}"),
        Err(ureq::Error::Status(429, _)) => bail!("Tumblr asked to slow down; it will carry on next time"),
        Err(ureq::Error::Status(n, _)) => bail!("Tumblr answered {n}"),
        // The address holds the key, so the error's own words are not repeated.
        Err(_) => bail!("Tumblr could not be reached"),
    };
    Ok(v["response"]["posts"].as_array().cloned().unwrap_or_default())
}

/// How it stands: which posts were deleted here, and whether the old ones are all in.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    whole: bool,
    /// Every post ever brought in, so one deleted here does not come back.
    seen: BTreeSet<String>,
    at: i64,
}

pub const STATE: &str = "tumblr-state";

/// When it was last asked, from the entries already open.
pub fn asked(all: &[Entry]) -> i64 {
    all.iter().find(|e| e.id == STATE).and_then(|e| serde_json::from_str::<State>(&e.body).ok()).map_or(0, |s| s.at)
}

/// Bring in what is new, and with `deep` read every post again for edits. Returns how many
/// came in and how many had changed.
pub fn sync(safe: &Safe, s: &mut Store, deep: bool) -> Result<(usize, usize)> {
    let have: HashMap<String, Entry> = safe.all(s)?.into_iter().map(|e| (e.id.clone(), e)).collect();
    let mut st: State = have.get(STATE).and_then(|e| serde_json::from_str(&e.body).ok()).unwrap_or_default();
    let keep = |s: &mut Store, st: &State| safe.put(s, &Entry { id: STATE.into(), kind: "state".into(), body: serde_json::to_string(st)?, ..Default::default() });
    let (blog, pass) = pass()?;
    let (mut before, mut new, mut edited) = (None, 0, 0);
    loop {
        let posts = page(&blog, &pass, before)?;
        let Some(last) = posts.last().and_then(|p| p["timestamp"].as_i64()) else {
            st.whole = true;
            break;
        };
        let mut fresh = 0;
        for p in &posts {
            let Some(n) = p["id_string"].as_str().filter(|n| !n.is_empty()) else { continue };
            let id = format!("post-{n}");
            match have.get(&id) {
                None if st.seen.contains(n) => {}
                None => {
                    let e = post(p, &id, &mut |u| picture(safe, s, u));
                    safe.put(s, &e)?;
                    st.seen.insert(n.into());
                    (fresh, new) = (fresh + 1, new + 1);
                }
                Some(e) => {
                    // Pictures are named as they are saved, so compare without them.
                    let now = post(p, &id, &mut |_| None);
                    if words(&now.body) != words(&e.body) {
                        let mut now = post(p, &id, &mut |u| picture(safe, s, u));
                        now.old = e.old.clone();
                        now.old.push((now_ms(), e.body.clone()));
                        safe.put(s, &now)?;
                        edited += 1;
                    }
                }
            }
        }
        keep(s, &st)?;
        if (fresh == 0 && st.whole && !deep) || before == Some(last) {
            break;
        }
        before = Some(last);
        std::thread::sleep(Duration::from_millis(250));
    }
    st.at = now_ms();
    keep(s, &st)?;
    Ok((new, edited))
}

/// The text alone, for telling whether a post was edited.
fn words(s: &str) -> String {
    s.lines().filter(|l| !l.starts_with("![") && !l.starts_with("[picture](")).collect::<Vec<_>>().join("\n").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn post(p: &Value, id: &str, get: &mut dyn FnMut(&str) -> Option<String>) -> Entry {
    let (title, body) = markdown(p, get);
    let ms = p["timestamp"].as_i64().unwrap_or(0) * 1000;
    Entry {
        id: id.into(),
        kind: "post".into(),
        title,
        body,
        day: chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string(),
        url: p["post_url"].as_str().unwrap_or("").into(),
        tags: p["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(String::from).collect(),
        from: "Tumblr".into(),
        at: ms,
        changed: ms,
        ..Default::default()
    }
}

/// Pictures come from Tumblr's own servers only.
fn picture(safe: &Safe, s: &mut Store, url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split('/').next()?;
    if !(host == "tumblr.com" || host.ends_with(".tumblr.com")) {
        return None;
    }
    let mut b = vec![];
    ureq::get(url).timeout(Duration::from_secs(30)).call().ok()?.into_reader().take(30 << 20).read_to_end(&mut b).ok()?;
    safe.put_pic(s, &b).ok()
}

/// A post's title and its Markdown. `get` fetches a picture and says where it put it.
fn markdown(p: &Value, get: &mut dyn FnMut(&str) -> Option<String>) -> (String, String) {
    let mut out = String::new();
    for t in p["trail"].as_array().into_iter().flatten() {
        let who = t["blog"]["name"].as_str().or(t["broken_blog_name"].as_str()).unwrap_or("someone");
        let b = blocks(&t["content"], get);
        out += &format!("> **{who}**\n>\n{}\n\n", b.lines().map(|l| format!("> {l}").trim_end().to_string()).collect::<Vec<_>>().join("\n"));
    }
    let own = blocks(&p["content"], get);
    out += &own;
    let first = own.lines().chain(out.lines()).map(|l| l.trim_start_matches(['#', '>', '*', '-', ' '])).find(|l| !l.is_empty() && !l.starts_with("![")).unwrap_or("");
    let plain: String = first.replace(['*', '~', '`', '[', ']'], "").split("(http").next().unwrap_or("").chars().take(60).collect();
    let title = if plain.trim().is_empty() { p["slug"].as_str().filter(|s| !s.is_empty()).map(|s| s.replace('-', " ")).unwrap_or("Picture".into()) } else { plain.trim().to_string() };
    (title, out.trim().to_string())
}

fn blocks(v: &Value, get: &mut dyn FnMut(&str) -> Option<String>) -> String {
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
                match best.and_then(|m| get(m["url"].as_str()?)) {
                    Some(at) => format!("![{}](sealed:{at})", s("alt_text").replace(['[', ']', '\n'], " ").trim()),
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
        let (t, md) = markdown(&p, &mut |u| { asked.push(u.to_string()); Some("pic-7".into()) });
        assert_eq!(t, "A day");
        assert_eq!(md, "> **moth**\n>\n> first\n\n# A day\n\né **bold** [link](https://a.b)\n\n- one\n- two\n\n![sky](sealed:pic-7)\n\n**Q**\n- A");
        assert_eq!(asked, ["https://64.media.tumblr.com/ok.jpg"]);
    }

    #[test]
    fn a_picture_alone_is_named_after_its_link() {
        let p = json!({"id_string": "7", "slug": "blue-hour", "content": [{"type": "image", "media": [{"url": "https://x.tumblr.com/a.jpg", "width": 1}]}]});
        assert_eq!(markdown(&p, &mut |_| Some("a".into())).0, "blue hour");
        assert_eq!(marks("ab", &json!([{"start": 0, "end": 99, "type": "italic"}, {"start": 5, "end": 2, "type": "bold"}])), "*ab*");
    }
}
