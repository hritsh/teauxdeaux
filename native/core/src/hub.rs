//! Client side of sync. The hub is `tdx serve` on the Air; this pushes our writes and
//! pulls everyone else's. Safe to repeat, safe to lose the connection half way.

use crate::{reader, store::{Change, Store, data_dir}};
use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io::Read, time::Duration};

#[derive(Serialize, Deserialize)]
pub struct SyncReq {
    pub node: String,
    pub since: i64,
    pub changes: Vec<Change>,
}

#[derive(Serialize, Deserialize)]
pub struct SyncRes {
    pub cursor: i64,
    pub changes: Vec<Change>,
    pub more: bool,
    /// Identity of the hub database. A new one means our cursors mean nothing to it.
    pub hub: String,
}

pub const PAGE: usize = 2000;

#[derive(Clone)]
pub struct Hub {
    pub url: String,
    token: String,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Synced {
    pub sent: usize,
    pub received: usize,
}

impl Hub {
    pub fn new(url: &str, token: &str) -> Self {
        Self { url: url.trim_end_matches('/').into(), token: token.trim().into() }
    }

    /// `hub.url` and `hub.token` beside the database. The token file is never synced or logged.
    pub fn configured() -> Option<Self> {
        let read = |n: &str| std::fs::read_to_string(data_dir().join(n)).ok().filter(|s| !s.trim().is_empty());
        Some(Self::new(read("hub.url")?.trim(), &read("hub.token")?))
    }

    fn call(&self, method: &str, path: &str, secs: u64) -> ureq::Request {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(4))
            .timeout(Duration::from_secs(secs))
            .build()
            .request(method, &format!("{}{path}", self.url))
            .set("Authorization", &format!("Bearer {}", self.token))
    }

    /// One question to the hub (or, under `/hermes`, to Hermes through it).
    pub fn ask(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value> {
        let r = self.call(method, path, 20);
        let r = match body {
            Some(b) => r.send_json(b),
            None => r.call(),
        };
        Ok(r.map_err(plain)?.into_json().unwrap_or(serde_json::Value::Null))
    }

    /// Post and hand back each line as it comes. `each` returns false to stop listening.
    pub fn stream(&self, path: &str, body: serde_json::Value, mut each: impl FnMut(&str) -> bool) -> Result<()> {
        let r = self.call("POST", path, 900).send_json(body).map_err(plain)?;
        for l in std::io::BufRead::lines(std::io::BufReader::new(r.into_reader())) {
            if !each(&l?) {
                break;
            }
        }
        Ok(())
    }

    pub fn sync(&self, s: &mut Store) -> Result<Synced> {
        let mut done = Synced::default();
        let num = |s: &Store, k: &str| s.meta(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        loop {
            let (sent_to, changes) = s.changes(num(s, "pushed"), true, None, PAGE)?;
            let n = changes.len();
            let full = sent_to > num(s, "pushed") && s.seq()? > sent_to;
            let res: SyncRes = self
                .call("POST", "/sync", 60)
                .send_json(serde_json::to_value(SyncReq { node: s.node.clone(), since: num(s, "pulled"), changes })?)
                .map_err(plain)?
                .into_json()
                .context("the hub answered with something else")?;
            if s.meta("hub").is_some_and(|h| h != res.hub) {
                // Rebuilt hub: send everything again. Merging makes the repeat harmless.
                s.set_meta("hub", &res.hub)?;
                s.set_meta("pushed", "0")?;
                s.set_meta("pulled", "0")?;
                continue;
            }
            done.sent += n;
            done.received += s.apply(&res.changes)?;
            s.set_meta("hub", &res.hub)?;
            s.set_meta("pushed", &sent_to.to_string())?;
            s.set_meta("pulled", &res.cursor.to_string())?;
            if !res.more && !full {
                break;
            }
        }
        self.sync_images(s)?;
        Ok(done)
    }

    /// Images are content-addressed files, so syncing them is just filling gaps.
    fn sync_images(&self, s: &Store) -> Result<()> {
        let mut want: HashSet<String> = s
            .conn
            .prepare("SELECT image FROM item WHERE image IS NOT NULL AND deleted_at IS NULL")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut st = s.conn.prepare("SELECT body FROM item WHERE body LIKE '%](%' AND deleted_at IS NULL")?;
        for body in st.query_map([], |r| r.get::<_, String>(0))? {
            for part in body?.split("](").skip(1) {
                if let Some(n) = part.split(')').next().filter(|n| reader::valid_blob(n)) {
                    want.insert(n.into());
                }
            }
        }
        let known: HashSet<String> = s.meta("blobs").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let mut have = known.clone();
        for name in want.iter().filter(|n| reader::valid_blob(n) && !known.contains(*n)) {
            let path = reader::blob_dir().join(name);
            if path.exists() {
                self.call("PUT", &format!("/blob/{name}"), 120).send_bytes(&std::fs::read(&path)?).map_err(plain)?;
            } else {
                let Ok(res) = self.call("GET", &format!("/blob/{name}"), 120).call() else { continue };
                let mut buf = vec![];
                res.into_reader().take(30 << 20).read_to_end(&mut buf)?;
                if reader::save_blob(&buf)? != *name {
                    continue;
                }
            }
            have.insert(name.clone());
        }
        if have != known {
            s.set_meta("blobs", &serde_json::to_string(&have)?)?;
        }
        Ok(())
    }

    /// Blocks until the hub has something newer than our cursor. True means "sync now".
    pub fn wait(&self, since: i64) -> Result<bool> {
        let r = self.call("GET", &format!("/wait?since={since}"), 330).call().map_err(plain)?;
        Ok(r.status() == 200)
    }
}

/// ureq errors can carry the URL and body; keep only what a person needs.
fn plain(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(401, _) => anyhow!("the hub refused the token"),
        ureq::Error::Status(c, r) => match r.into_json::<serde_json::Value>().ok().and_then(|v| v["error"].as_str().map(String::from)) {
            Some(e) => anyhow!("{e}"),
            None => anyhow!("the hub answered {c}"),
        },
        ureq::Error::Transport(t) => anyhow!("hub unreachable ({})", t.kind()),
    }
}
