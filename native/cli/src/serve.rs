//! The hub: a small HTTP server over one SQLite file. Meant to sit on the Air behind
//! `tailscale serve`, so it binds to localhost and still wants a token.

use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{io::Read, sync::{Arc, Condvar, Mutex, PoisonError}, time::{Duration, Instant}};
use tdx_core::{hub::{PAGE, SyncReq, SyncRes}, models, poke, reader, store::{Store, data_dir, new_id}, ticktick};
use tiny_http::{Header, Method, Request, Response, Server};

struct Shared {
    store: Mutex<Store>,
    changed: Condvar,
    gen_: Mutex<u64>,
    token: String,
}

impl Shared {
    fn bump(&self) {
        *self.gen_.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.changed.notify_all();
    }
}

fn token() -> Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = data_dir().join("hub.token");
    if let Ok(t) = std::fs::read_to_string(&path)
        && !t.trim().is_empty()
    {
        return Ok(t.trim().into());
    }
    std::fs::create_dir_all(data_dir())?;
    std::fs::set_permissions(data_dir(), std::os::unix::fs::PermissionsExt::from_mode(0o700)).ok();
    let mut raw = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut raw)?;
    let t: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
    std::io::Write::write_all(&mut f, t.as_bytes())?;
    Ok(t)
}

pub fn run(port: u16) -> Result<()> {
    let mut store = Store::open_default()?;
    store.ensure_defaults()?;
    let sh = Arc::new(Shared { store: Mutex::new(store), changed: Condvar::new(), gen_: Mutex::new(0), token: token()? });
    let server = Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("port {port}: {e}"))?;
    println!("hub on 127.0.0.1:{port}");

    let s = sh.clone();
    // `tdx` on this same machine writes the file directly and pokes us.
    std::thread::spawn(move || poke::listen("hub", |_| s.bump()));
    let s = sh.clone();
    std::thread::spawn(move || ticktick_loop(&s));

    for req in server.incoming_requests() {
        let s = sh.clone();
        // One short-lived thread per request; the tailnet has a handful of clients.
        std::thread::Builder::new().stack_size(512 * 1024).spawn(move || handle(&s, req)).ok();
    }
    Ok(())
}

/// TickTick has no webhooks, so this is the one timer in the system: a single request
/// every three minutes, plus one shortly after any change here. No token, no traffic.
fn ticktick_loop(sh: &Shared) {
    let mut seen = 0;
    loop {
        let token = std::fs::read_to_string(data_dir().join("ticktick.token")).unwrap_or_default();
        if !token.trim().is_empty() {
            // Its own connection: TickTick can take half a minute to answer, and the Macs and
            // the watch must not wait for it.
            match Store::open_default() {
                Ok(mut st) => {
                    let before = st.seq().unwrap_or(0);
                    let r = tick(&mut st, &token);
                    ticktick::last_error(&st, &r);
                    if let Err(e) = &r {
                        eprintln!("ticktick: {e}");
                    }
                    if st.seq().unwrap_or(0) != before {
                        sh.bump();
                    }
                }
                Err(e) => eprintln!("ticktick: {e}"),
            }
            seen = *sh.gen_.lock().unwrap_or_else(PoisonError::into_inner);
        }
        let g = sh.gen_.lock().unwrap_or_else(PoisonError::into_inner);
        let (g, t) = sh.changed.wait_timeout_while(g, Duration::from_secs(180), |g| *g == seen).unwrap();
        seen = *g;
        drop(g);
        if !t.timed_out() {
            std::thread::sleep(Duration::from_secs(8)); // let a burst of edits finish
            seen = *sh.gen_.lock().unwrap_or_else(PoisonError::into_inner);
        }
    }
}

pub fn tick(st: &mut Store, token: &str) -> Result<ticktick::Report> {
    let tz = st.get("pref", "tz", "value")?.as_str().and_then(|t| t.parse().ok()).unwrap_or(chrono_tz::America::Chicago);
    let mut api = ticktick::Http::connect(token, tz)?;
    ticktick::sync(st, &mut api)
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (p, q)| x | (p ^ q)) == 0
}

fn handle(sh: &Shared, mut req: Request) {
    let authed = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))
        .and_then(|h| h.value.as_str().strip_prefix("Bearer "))
        .is_some_and(|t| same(t, &sh.token));
    if !authed {
        req.respond(Response::empty(401)).ok();
        return;
    }
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let out = match (req.method(), path) {
        (Method::Post, "/sync") => read(&mut req, 64 << 20).and_then(|b| sync(sh, &b)),
        (Method::Post, "/capture") => read(&mut req, 1 << 20).and_then(|b| capture(sh, &b)),
        (Method::Get, "/wait") => {
            let since = query.split('&').find_map(|p| p.strip_prefix("since=")).and_then(|v| v.parse().ok()).unwrap_or(0);
            let code = if wait(sh, since) { 200 } else { 204 };
            req.respond(Response::empty(code)).ok();
            return;
        }
        (Method::Get, "/health") => health(sh),
        (Method::Get, "/hermes/health") => hermes("GET", "/health", vec![]).and_then(|r| Ok(r.into_json()?)),
        (Method::Get, "/hermes/models") => std::env::var("HOME").map_err(Into::into).and_then(|h| models::hermes(std::path::Path::new(&h).join(".hermes").as_path())).map(|(now, v)| json!({"now": now, "models": v})),
        (Method::Post, "/hermes/v1/chat/completions") => match read(&mut req, 1 << 20).and_then(|b| hermes("POST", "/v1/chat/completions", b)) {
            Ok(r) => {
                pass(req, r).ok();
                return;
            }
            Err(e) => Err(e),
        },
        (Method::Get, p) if p.starts_with("/blob/") => {
            let name = &p[6..];
            let file = reader::valid_blob(name).then(|| std::fs::File::open(reader::blob_dir().join(name)).ok()).flatten();
            match file {
                Some(f) => req.respond(Response::from_file(f)).ok(),
                None => req.respond(Response::empty(404)).ok(),
            };
            return;
        }
        (Method::Put, p) if p.starts_with("/blob/") => {
            let name = p[6..].to_string();
            read(&mut req, 30 << 20).and_then(|b| {
                anyhow::ensure!(reader::valid_blob(&name), "bad name");
                let got = reader::save_blob(&b)?;
                anyhow::ensure!(got == name, "content does not match its name");
                Ok(json!({"ok": true}))
            })
        }
        _ => {
            req.respond(Response::empty(404)).ok();
            return;
        }
    };
    let (code, body) = match out {
        Ok(v) => (200, v),
        Err(e) => (400, json!({"error": e.to_string()})),
    };
    let h = Header::from_bytes("Content-Type", "application/json").unwrap();
    req.respond(Response::from_string(body.to_string()).with_status_code(code).with_header(h)).ok();
}

/// Hermes on this machine. Its key stays here: the Macs only ever hold the hub's token.
fn hermes(method: &str, path: &str, body: Vec<u8>) -> Result<ureq::Response> {
    let home = std::env::var("HOME")?;
    let c: serde_yaml_ng::Value = serde_yaml_ng::from_str(&std::fs::read_to_string(format!("{home}/.hermes/config.yaml")).context("Hermes is not set up on the hub")?)?;
    let x = &c["platforms"]["api_server"]["extra"];
    let key = x["key"].as_str().context("Hermes has no API key in its config")?;
    let port = x["port"].as_u64().unwrap_or(8642);
    let r = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .timeout_read(Duration::from_secs(600))
        .build()
        .request(method, &format!("http://127.0.0.1:{port}{path}"))
        .set("Authorization", &format!("Bearer {key}"))
        .set("Content-Type", "application/json");
    match if body.is_empty() { r.call() } else { r.send_bytes(&body) } {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(n, r)) => {
            let v: Value = r.into_json().unwrap_or_default();
            anyhow::bail!("Hermes said {n}: {}", v["error"]["message"].as_str().unwrap_or("no reason given"))
        }
        Err(_) => anyhow::bail!("Hermes is not running on the Air"),
    }
}

/// Hand an answer on as it is written. The server's own responses wait to fill a buffer.
fn pass(req: Request, r: ureq::Response) -> std::io::Result<()> {
    use std::io::Write;
    let kind = r.content_type().to_string();
    let (mut from, mut to) = (r.into_reader(), req.into_writer());
    write!(to, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nTransfer-Encoding: chunked\r\n\r\n")?;
    let mut b = [0; 4096];
    loop {
        match from.read(&mut b)? {
            0 => {
                to.write_all(b"0\r\n\r\n")?;
                return to.flush();
            }
            n => {
                write!(to, "{n:x}\r\n")?;
                to.write_all(&b[..n])?;
                to.write_all(b"\r\n")?;
            }
        }
        to.flush()?;
    }
}

fn read(req: &mut Request, max: u64) -> Result<Vec<u8>> {
    let mut b = vec![];
    req.as_reader().take(max + 1).read_to_end(&mut b)?;
    anyhow::ensure!(b.len() as u64 <= max, "too large");
    Ok(b)
}

fn sync(sh: &Shared, body: &[u8]) -> Result<Value> {
    let r: SyncReq = serde_json::from_slice(body).context("bad sync request")?;
    let mut st = sh.store.lock().unwrap_or_else(PoisonError::into_inner);
    let n = st.apply(&r.changes)?;
    let (cursor, changes) = st.changes(r.since, false, Some(&r.node), PAGE)?;
    let more = st.seq()? > cursor;
    let hub = st.node.clone();
    drop(st);
    if n > 0 {
        sh.bump();
    }
    Ok(serde_json::to_value(SyncRes { cursor, changes, more, hub })?)
}

/// `{"id": "...", "text": "...", "source": "pebble"}`. Repeat the id to retry safely.
fn capture(sh: &Shared, body: &[u8]) -> Result<Value> {
    let v: Value = serde_json::from_slice(body).context("bad capture")?;
    let text = v["text"].as_str().unwrap_or("").trim();
    anyhow::ensure!(!text.is_empty(), "no text");
    let id = v["id"].as_str().filter(|i| i.len() <= 80 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).map(String::from).unwrap_or_else(new_id);
    let source = v["source"].as_str().unwrap_or("hub");
    let mut st = sh.store.lock().unwrap_or_else(PoisonError::into_inner);
    let now = st.now_there();
    let ids = st.capture(&id, text, source, now)?;
    let items = ids
        .iter()
        .map(|i| Ok(json!({"id": i, "kind": st.get("item", i, "kind")?, "title": st.get("item", i, "title")?, "date": st.get("item", i, "due_date")?, "time": st.get("item", i, "due_time")?})))
        .collect::<Result<Vec<_>>>()?;
    drop(st);
    sh.bump();
    Ok(json!({"id": id, "items": items}))
}

fn wait(sh: &Shared, since: i64) -> bool {
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let g = *sh.gen_.lock().unwrap_or_else(PoisonError::into_inner);
        if sh.store.lock().unwrap_or_else(PoisonError::into_inner).seq().unwrap_or(0) > since {
            return true;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        let lock = sh.gen_.lock().unwrap_or_else(PoisonError::into_inner);
        drop(sh.changed.wait_timeout_while(lock, left, |x| *x == g).unwrap());
    }
}

fn health(sh: &Shared) -> Result<Value> {
    let st = sh.store.lock().unwrap_or_else(PoisonError::into_inner);
    let n: i64 = st.conn.query_row("SELECT count(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))?;
    Ok(json!({"ok": true, "items": n, "seq": st.seq()?, "ticktick": st.meta("ticktick").and_then(|t| serde_json::from_str::<Value>(&t).ok())}))
}
