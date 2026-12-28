//! The hub: a small HTTP server over one SQLite file. Meant to sit on the Air behind
//! `tailscale serve`, so it binds to localhost and still wants a token.

use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{io::Read, sync::{Arc, Condvar, Mutex}, time::{Duration, Instant}};
use tdx_core::{hub::{PAGE, SyncReq, SyncRes}, poke, reader, store::{Store, data_dir, new_id}, ticktick};
use tiny_http::{Header, Method, Request, Response, Server};

struct Shared {
    store: Mutex<Store>,
    changed: Condvar,
    gen_: Mutex<u64>,
    token: String,
}

impl Shared {
    fn bump(&self) {
        *self.gen_.lock().unwrap() += 1;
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
            let mut st = sh.store.lock().unwrap();
            let before = st.seq().unwrap_or(0);
            let r = tick(&mut st, &token);
            ticktick::last_error(&st, &r);
            if let Err(e) = &r {
                eprintln!("ticktick: {e}");
            }
            let moved = st.seq().unwrap_or(0) != before;
            drop(st);
            if moved {
                sh.bump();
            }
            seen = *sh.gen_.lock().unwrap();
        }
        let g = sh.gen_.lock().unwrap();
        let (g, t) = sh.changed.wait_timeout_while(g, Duration::from_secs(180), |g| *g == seen).unwrap();
        seen = *g;
        drop(g);
        if !t.timed_out() {
            std::thread::sleep(Duration::from_secs(8)); // let a burst of edits finish
            seen = *sh.gen_.lock().unwrap();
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

fn read(req: &mut Request, max: u64) -> Result<Vec<u8>> {
    let mut b = vec![];
    req.as_reader().take(max + 1).read_to_end(&mut b)?;
    anyhow::ensure!(b.len() as u64 <= max, "too large");
    Ok(b)
}

fn sync(sh: &Shared, body: &[u8]) -> Result<Value> {
    let r: SyncReq = serde_json::from_slice(body).context("bad sync request")?;
    let mut st = sh.store.lock().unwrap();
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
    let mut st = sh.store.lock().unwrap();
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
        let g = *sh.gen_.lock().unwrap();
        if sh.store.lock().unwrap().seq().unwrap_or(0) > since {
            return true;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        let lock = sh.gen_.lock().unwrap();
        drop(sh.changed.wait_timeout_while(lock, left, |x| *x == g).unwrap());
    }
}

fn health(sh: &Shared) -> Result<Value> {
    let st = sh.store.lock().unwrap();
    let n: i64 = st.conn.query_row("SELECT count(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))?;
    Ok(json!({"ok": true, "items": n, "seq": st.seq()?, "ticktick": st.meta("ticktick").and_then(|t| serde_json::from_str::<Value>(&t).ok())}))
}
