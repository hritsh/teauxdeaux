//! The slow work, on one background thread: reading the vault, labelling tasks, searching,
//! calendar events. It sleeps until asked. The Swift helper it uses quits by itself after a
//! minute, and is started again when next needed.

use crate::app::Msg;
use std::{collections::HashSet, sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel}, time::Duration};
use tdx_core::{helper::Helper, index::Index, model::Board, vault::Vault};

pub enum Job {
    /// (id, title, notes): find a category and an icon.
    Label(Vec<(String, String, String)>),
    /// Read what changed in the vault and the board.
    Index(Box<Board>),
    /// A number to match the answer with, the words, and whether to look for meaning too.
    Find(u64, String, bool),
    Links(String),
    Events(String, String),
    /// Judge every note again after the private list changed.
    Rejudge,
}

struct Brain {
    helper: Option<Helper>,
    tx: async_channel::Sender<Msg>,
    tried: HashSet<String>,
}

impl Brain {
    /// Run something on the helper, starting it if it has gone to sleep.
    fn with<T>(&mut self, f: impl Fn(&mut Helper) -> anyhow::Result<T>) -> anyhow::Result<T> {
        for fresh in [false, true] {
            if self.helper.is_none() || fresh {
                self.helper = Helper::start();
            }
            let Some(h) = &mut self.helper else { anyhow::bail!("the helper is missing") };
            match f(h) {
                // A helper that quit while idle looks like a closed pipe: try once more.
                Err(e) if !fresh && (e.to_string().contains("stopped") || e.downcast_ref::<std::io::Error>().is_some()) => {}
                r => return r,
            }
        }
        anyhow::bail!("the helper keeps stopping")
    }
}

pub fn start(tx: async_channel::Sender<Msg>) -> Sender<Job> {
    let (go, rx) = channel();
    std::thread::Builder::new().name("brain".into()).spawn(move || work(rx, Brain { helper: None, tx, tried: HashSet::new() })).ok();
    go
}

fn work(rx: Receiver<Job>, mut b: Brain) {
    let vault = Vault::open();
    let mut index = Index::open().ok();
    // Vectors are filled in while nothing else is waiting.
    let mut owed = true;
    let mut pause = 4000;
    loop {
        let job = if owed && index.is_some() {
            match rx.recv_timeout(Duration::from_millis(pause)) {
                Ok(j) => Some(j),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            match rx.recv() {
                Ok(j) => Some(j),
                Err(_) => return,
            }
        };
        pause = if job.is_some() { 4000 } else { 20 };
        match job {
            None => {
                let mut left = 1;
                owed = b.with(|_| Ok(())).is_ok()
                    && index.as_mut().zip(b.helper.as_mut()).is_some_and(|(i, h)| {
                        i.embed(h, || {
                            left -= 1;
                            left >= 0
                        })
                        .is_ok_and(|n| n > 0)
                    });
            }
            Some(Job::Label(v)) => {
                for (id, title, more) in v {
                    if !b.tried.insert(id.clone()) {
                        continue;
                    }
                    if let Ok((cat, icon)) = b.with(|h| h.classify(&title, &more)) {
                        if b.tx.send_blocking(Msg::Labelled(id, cat, icon)).is_err() {
                            return;
                        }
                    }
                }
            }
            Some(Job::Index(board)) => {
                if let Some(v) = &vault {
                    b.tx.send_blocking(Msg::Files(v.files())).ok();
                }
                if let Some(i) = &mut index {
                    let n = i.refresh(vault.as_ref(), &board).unwrap_or(0);
                    owed |= n > 0;
                    if n > 0 {
                        b.tx.send_blocking(Msg::Indexed).ok();
                    }
                }
            }
            Some(Job::Rejudge) => {
                if let Some(i) = &index {
                    i.forget().ok();
                }
            }
            Some(Job::Find(n, q, deep)) => {
                let near = if deep { b.with(|h| h.embed(&[q.clone()])).ok().and_then(|v| v.into_iter().next()) } else { None };
                let hits = index.as_ref().and_then(|i| i.search(&q, near.as_deref(), false, 12).ok()).unwrap_or_default();
                b.tx.send_blocking(Msg::Found(n, hits)).ok();
            }
            Some(Job::Links(p)) => {
                let v = index.as_ref().and_then(|i| i.backlinks(&p).ok()).unwrap_or_default();
                b.tx.send_blocking(Msg::Links(p, v)).ok();
            }
            Some(Job::Events(from, to)) => {
                let r = b.with(|h| h.events(&from, &to));
                b.tx.send_blocking(Msg::Events(r.map_err(|e| e.to_string()))).ok();
            }
        }
    }
}
