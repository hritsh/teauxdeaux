//! The small Swift program beside the app that reaches Apple's on-device models and Touch
//! ID. One JSON object per line each way. Nothing it handles leaves the Mac. Where it is
//! missing (the hub on the Air, an older macOS) callers carry on without it.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::{BufRead, BufReader, Write}, process::{Child, ChildStdin, ChildStdout, Command, Stdio}};

/// Something on a calendar. Read only, never stored or synced: the calendar is the truth.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Event {
    pub id: String,
    pub title: String,
    /// First and last day it touches.
    pub day: String,
    pub last: String,
    /// "14:00", or empty for all day.
    pub at: String,
    pub until: String,
    pub calendar: String,
    /// Its account and name, which is what hiding goes by.
    pub cal: String,
    /// A birthday or a holiday: worth knowing, not worth a row.
    pub quiet: bool,
    pub color: String,
    pub place: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Cal {
    pub key: String,
    pub name: String,
    pub account: String,
    pub color: String,
}

pub struct Helper {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
}

impl Helper {
    pub fn start() -> Option<Self> {
        let me = std::env::current_exe().ok()?.canonicalize().ok()?;
        let bin = std::env::var_os("BEDROQ_HELPER").map(Into::into).unwrap_or(me.with_file_name("bedroq-helper"));
        let bin: std::path::PathBuf = if bin.exists() { bin } else { "/Applications/bedroq.app/Contents/MacOS/bedroq-helper".into() };
        let mut child = Command::new(bin).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        Some(Self { stdin: child.stdin.take()?, out: BufReader::new(child.stdout.take()?), child })
    }

    pub fn ask(&mut self, q: Value) -> Result<Value> {
        writeln!(self.stdin, "{q}")?;
        self.stdin.flush()?;
        let mut l = String::new();
        if self.out.read_line(&mut l)? == 0 {
            bail!("the helper stopped");
        }
        let v: Value = serde_json::from_str(&l)?;
        match v["error"].as_str() {
            Some(e) => bail!("{e}"),
            None => Ok(v),
        }
    }

    /// Category and icon for one task, from fixed lists.
    pub fn classify(&mut self, title: &str, more: &str) -> Result<(String, String)> {
        let v = self.ask(json!({"op": "classify", "title": title, "more": more}))?;
        Ok((v["category"].as_str().context("no category")?.into(), v["icon"].as_str().unwrap_or("").into()))
    }

    pub fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let v = self.ask(json!({"op": "embed", "texts": texts}))?;
        Ok(serde_json::from_value(v["v"].clone())?)
    }

    /// One word on something private: whether it is "personal", or its "mood". Empty if the
    /// model would not say.
    pub fn feel(&mut self, what: &str, text: &str) -> Result<String> {
        Ok(self.ask(json!({"op": "feel", "what": what, "text": text}))?["word"].as_str().unwrap_or("").into())
    }

    /// Events between two days, from the Mac's own Calendar. Asks for permission once.
    pub fn events(&mut self, from: &str, to: &str) -> Result<(Vec<Event>, Vec<Cal>)> {
        let v = self.ask(json!({"op": "events", "from": from, "to": to}))?;
        Ok((serde_json::from_value(v["events"].clone())?, serde_json::from_value(v["calendars"].clone())?))
    }

    pub fn unlock(&mut self, why: &str) -> Result<()> {
        self.ask(json!({"op": "auth", "why": why})).map(|_| ())
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}
