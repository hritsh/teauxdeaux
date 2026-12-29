//! The small Swift program beside the app that reaches Apple's on-device models and Touch
//! ID. One JSON object per line each way. Nothing it handles leaves the Mac. Where it is
//! missing (the hub on the Air, an older macOS) callers carry on without it.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{io::{BufRead, BufReader, Write}, process::{Child, ChildStdin, ChildStdout, Command, Stdio}};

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
