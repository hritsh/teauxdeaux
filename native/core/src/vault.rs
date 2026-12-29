//! Your Obsidian vault, edited in place. The same files Obsidian and LiveSync use, so there
//! is one copy of every note. Three promises: never write over a change made elsewhere,
//! keep the old version of anything overwritten, never leave the vault folder.

use crate::{reader, store::data_dir};
use anyhow::{Context, Result, bail};
use regex::{Captures, Regex};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::{Component, Path, PathBuf}, sync::LazyLock, time::UNIX_EPOCH};

static WIKI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(!?)\[\[([^\]\|#\n]*)(#[^\]\|\n]*)?(?:\|([^\]\n]*))?\]\]").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\s)#([A-Za-z][\w/-]*)").unwrap());

/// Notes no cloud model may see, unless you edit `private.txt` (one path or folder a line).
pub const PRIVATE: &str = "Memory/Health and routines.md\nMemory/People.md\nlog/\njournal/\nJournal/\ndiary/\nemail/\n";

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    /// Relative to the vault, with forward slashes.
    pub path: String,
    pub mtime: i64,
    pub size: u64,
}

impl File {
    pub fn name(&self) -> &str {
        stem(&self.path)
    }
}

pub fn stem(path: &str) -> &str {
    let f = path.rsplit('/').next().unwrap_or(path);
    f.strip_suffix(".md").or(f.strip_suffix(".canvas")).unwrap_or(f)
}

pub fn ext(path: &str) -> String {
    path.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase())
}

pub fn is_image(path: &str) -> bool {
    ["png", "jpg", "jpeg", "gif", "webp", "svg"].contains(&ext(path).as_str())
}

pub fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, Debug)]
pub struct Vault {
    pub root: PathBuf,
}

pub enum Saved {
    /// Written; the new content's hash.
    Ok(String),
    /// Someone else changed the file since it was opened. Nothing was written.
    Changed(String),
}

impl Vault {
    /// `vault` in the data folder names it; otherwise the usual place, if it is there.
    pub fn open() -> Option<Self> {
        let named = std::fs::read_to_string(data_dir().join("vault")).ok().map(|s| PathBuf::from(s.trim()));
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let root = named.or_else(|| std::env::var_os("TDX_DIR").is_none().then(|| home.join("Documents/Obsidian Vault")))?;
        root.is_dir().then(|| Self { root: root.canonicalize().unwrap_or(root) })
    }

    /// A path inside the vault, or an error. Refuses `..`, absolute paths, hidden folders and
    /// links that lead out.
    pub fn at(&self, rel: &str) -> Result<PathBuf> {
        let p = Path::new(rel);
        if rel.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.'))) {
            bail!("not a path in the vault: {rel}");
        }
        let full = self.root.join(p);
        let mut up = full.as_path();
        while !up.exists() {
            up = up.parent().context("no such folder")?;
        }
        if !up.canonicalize()?.starts_with(&self.root) {
            bail!("that leads outside the vault");
        }
        Ok(full)
    }

    /// Notes, canvases and pictures. Hidden folders, apps and code folders are skipped.
    pub fn files(&self) -> Vec<File> {
        let mut out = vec![];
        let mut dirs = vec![self.root.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Ok(t) = e.file_type() else { continue };
                if name.starts_with('.') || t.is_symlink() {
                    continue;
                }
                if t.is_dir() {
                    if !name.ends_with(".app") && !["node_modules", "__pycache__", "target"].contains(&name.as_str()) {
                        dirs.push(e.path());
                    }
                    continue;
                }
                let x = ext(&name);
                if x != "md" && x != "canvas" && !is_image(&name) {
                    continue;
                }
                let (Ok(m), Ok(rel)) = (e.metadata(), e.path().strip_prefix(&self.root).map(|p| p.to_string_lossy().into_owned())) else { continue };
                let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
                out.push(File { path: rel, mtime, size: m.len() });
            }
        }
        out.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
        out
    }

    pub fn read(&self, rel: &str) -> Result<String> {
        let p = self.at(rel)?;
        if std::fs::metadata(&p)?.len() > 8 << 20 {
            bail!("{rel} is too large to edit here");
        }
        std::fs::read_to_string(&p).with_context(|| format!("reading {rel}"))
    }

    /// Save if the file is still what it was when read (`was` is that content's hash; None
    /// means it must not exist yet).
    pub fn write(&self, rel: &str, text: &str, was: Option<&str>) -> Result<Saved> {
        let p = self.at(rel)?;
        let now = std::fs::read_to_string(&p).ok();
        match (&now, was) {
            (Some(n), Some(w)) if hash(n) != w => return Ok(Saved::Changed(n.clone())),
            (Some(n), None) => return Ok(Saved::Changed(n.clone())),
            (Some(n), _) if n == text => return Ok(Saved::Ok(hash(text))),
            (Some(n), _) => keep_version(rel, n),
            _ => {}
        }
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        // A temporary file and a rename, so a crash or LiveSync never sees half a note.
        let tmp = p.with_file_name(format!(".{}.bedroq", p.file_name().unwrap_or_default().to_string_lossy()));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &p)?;
        Ok(Saved::Ok(hash(text)))
    }

    /// A free name in `folder`: "Untitled", "Untitled 2", …
    pub fn fresh(&self, folder: &str, name: &str, ext: &str) -> String {
        let name = clean_name(name);
        let dir = if folder.is_empty() { String::new() } else { format!("{}/", folder.trim_end_matches('/')) };
        (1..).map(|n| if n == 1 { format!("{dir}{name}.{ext}") } else { format!("{dir}{name} {n}.{ext}") }).find(|p| !self.root.join(p).exists()).unwrap()
    }

    /// Store a picture beside the notes, compressed, and return its path.
    pub fn attach(&self, bytes: &[u8]) -> Result<String> {
        let b = reader::shrink(bytes);
        let Some(x) = reader::sniff(&b) else { bail!("not a picture") };
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let rel = self.fresh("attachments", &format!("image-{stamp}"), x);
        let p = self.at(&rel)?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, b)?;
        Ok(rel)
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        let (a, b) = (self.at(from)?, self.at(to)?);
        if b.exists() {
            bail!("{to} already exists");
        }
        if let Some(d) = b.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::rename(a, b)?;
        Ok(())
    }

    /// Into the vault's own `.trash`, the way Obsidian can. Nothing is ever erased.
    pub fn trash(&self, rel: &str) -> Result<()> {
        let p = self.at(rel)?;
        let to = self.root.join(".trash");
        std::fs::create_dir_all(&to)?;
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut t = to.join(&name);
        if t.exists() {
            t = to.join(format!("{} {name}", crate::store::now_ms()));
        }
        std::fs::rename(p, t)?;
        Ok(())
    }

    /// Gone, with its kept versions: for a note that now lives encrypted.
    pub fn erase(&self, rel: &str) -> Result<()> {
        std::fs::remove_file(self.at(rel)?)?;
        std::fs::remove_dir_all(versions(rel)).ok();
        Ok(())
    }

    /// Which of these are private by where they are. Front matter is only seen on opening.
    pub fn shut(&self, files: &[File]) -> HashSet<String> {
        let list = private_list();
        files.iter().filter(|f| listed(&list, &f.path)).map(|f| f.path.clone()).collect()
    }

    /// True for anything an agent on someone else's computer must not read.
    pub fn private(&self, rel: &str, text: &str) -> bool {
        listed(&private_list(), rel)
            || front(text).is_some_and(|f| f.lines().any(|l| matches!(l.split_once(':').map(|(k, v)| (k.trim(), v.trim())), Some(("private" | "fingerprint-lock", "true" | "yes")))))
    }

    /// Kept from agents: private, or marked `agents: no`, which opens without Touch ID.
    pub fn hidden(&self, rel: &str, text: &str) -> bool {
        self.private(rel, text)
            || front(text).is_some_and(|f| f.lines().any(|l| matches!(l.split_once(':').map(|(k, v)| (k.trim(), v.trim())), Some(("agents", "no" | "false")))))
    }
}

fn private_list() -> Vec<String> {
    let t = std::fs::read_to_string(data_dir().join("private.txt")).unwrap_or(PRIVATE.into());
    t.lines().map(|l| l.trim().trim_end_matches('/').to_lowercase()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

fn listed(list: &[String], rel: &str) -> bool {
    let low = rel.to_lowercase();
    list.iter().any(|l| low.strip_prefix(l.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/')))
}

/// Two edits of one text, if they touched different parts of it.
pub fn merge(base: &str, mine: &str, theirs: &str) -> Option<String> {
    // The single stretch of lines each side replaced: (from, to, new lines).
    let cut = |new: &str| -> (usize, usize, String) {
        let (b, n): (Vec<&str>, Vec<&str>) = (base.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
        let a = b.iter().zip(&n).take_while(|(x, y)| x == y).count();
        let z = b[a..].iter().rev().zip(n[a..].iter().rev()).take_while(|(x, y)| x == y).count();
        (a, b.len() - z, n[a..n.len() - z].concat())
    };
    let (m, t) = (cut(mine), cut(theirs));
    if m == t || theirs == base {
        return Some(mine.into());
    }
    if mine == base {
        return Some(theirs.into());
    }
    let (x, y) = if (m.0, m.1) <= (t.0, t.1) { (m, t) } else { (t, m) };
    // Touching edits (both added a line at the same place) are a clash too.
    if x.1 >= y.0 {
        return None;
    }
    let b: Vec<&str> = base.split_inclusive('\n').collect();
    Some([&b[..x.0].concat(), &x.2, &b[x.1..y.0].concat(), &y.2, &b[y.1..].concat()].map(|s| s.as_str()).concat())
}

/// Point links to a note at its new name. Only links that did mean this note change.
pub fn relink(text: &str, files: &[File], from: &str, to: &str) -> String {
    WIKI.replace_all(text, |c: &Captures| {
        let old = c[2].trim();
        if resolve(files, old).is_none_or(|f| f.path != from) {
            return c[0].to_string();
        }
        let new = if old.contains('/') { to.strip_suffix(".md").unwrap_or(to) } else { stem(to) };
        format!("{}[[{new}{}{}]]", &c[1], c.get(3).map_or("", |m| m.as_str()), c.get(4).map_or(String::new(), |m| format!("|{}", m.as_str())))
    })
    .into_owned()
}

/// The link the cursor is in, if any: (target, whether it is a wiki link).
pub fn link_at(text: &str, at: usize) -> Option<(String, bool)> {
    if let Some(c) = WIKI.captures_iter(text).find(|c| c.get(0).is_some_and(|m| m.start() <= at && at <= m.end())) {
        return Some((c[2].trim().to_string(), true));
    }
    static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://[^\s<>)\]]+").unwrap());
    URL.find_iter(text).find(|m| m.start() <= at && at <= m.end()).map(|m| (m.as_str().to_string(), false))
}

/// A path as it is written in text: on disk (`/Users/…`, `~/…`), or something with a slash
/// or a note's ending, which may be in the vault.
static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:~/|/Users/|/Applications/|/Volumes/)[^\s`"'<>|)\]]+|[\w.-]+/[^\s`"'<>|)\]]*|[\w.-]+\.(?:md|canvas)\b"#).unwrap());

/// Whether what stands between backticks is a path rather than code.
fn is_path(s: &str) -> bool {
    let s = s.trim();
    let disk = ["~/", "/Users/", "/Applications/", "/Volumes/"].iter().any(|p| s.starts_with(p));
    !s.contains(['*', '$', '{', '(', '=', '"', '<', '|']) && !s.contains("//") && !s.contains(" /") && !s.contains("/ ") && (disk || (!s.starts_with(['/', '-']) && (s.contains('/') || s.ends_with(".md") || s.ends_with(".canvas"))))
}

/// The plain path the cursor is in. Between backticks it may have spaces.
pub fn path_at(text: &str, at: usize) -> Option<String> {
    let b = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = text[b..].lines().next()?;
    let at = at - b;
    let mut from = 0;
    for (i, part) in line.split('`').enumerate() {
        let r = from..from + part.len();
        from = r.end + 1;
        if i % 2 == 1 && r.start <= at && at <= r.end {
            return is_path(part).then(|| part.trim().to_string());
        }
    }
    PATH.find_iter(line).find(|m| m.start() <= at && at <= m.end()).map(|m| m.as_str().trim_end_matches(['.', ',', ':', ';']).trim().to_string())
}

/// What a written path is, given the folder it was written in.
#[derive(Debug, PartialEq)]
pub enum Place {
    Note(String),
    Folder(String),
    /// Outside the vault.
    Disk(PathBuf),
}

pub fn place(v: &Vault, files: &[File], path: &str, near: &str) -> Option<Place> {
    let p = path.trim().trim_end_matches('/');
    let full = match p.strip_prefix("~/") {
        Some(r) => PathBuf::from(std::env::var_os("HOME")?).join(r),
        None => PathBuf::from(p),
    };
    let rel = if full.is_absolute() {
        match full.strip_prefix(&v.root) {
            Ok(r) => r.to_string_lossy().into_owned(),
            Err(_) => return full.exists().then_some(Place::Disk(full)),
        }
    } else {
        p.trim_start_matches("./").to_string()
    };
    let beside = if near.is_empty() { rel.clone() } else { format!("{near}/{rel}") };
    for r in [&beside, &rel] {
        // Macs do not mind capitals in a path, so neither does this.
        let same = |p: &str| p.get(..r.len()).is_some_and(|x| x.to_lowercase() == r.to_lowercase());
        if let Some(f) = files.iter().find(|f| same(&f.path) && f.path[r.len()..].starts_with('/')) {
            return Some(Place::Folder(f.path[..r.len()].into()));
        }
        if let Some(f) = files.iter().find(|f| f.path == *r || f.path.strip_suffix(".md") == Some(r)) {
            return Some(Place::Note(f.path.clone()));
        }
    }
    resolve(files, &rel).map(|f| Place::Note(f.path.clone()))
}

/// The folders and the files directly in `dir`, each by name.
pub fn inside(files: &[File], dir: &str) -> (Vec<String>, Vec<String>) {
    let (mut dirs, mut notes) = (std::collections::BTreeSet::new(), vec![]);
    for f in files {
        let Some(rest) = (if dir.is_empty() { Some(f.path.as_str()) } else { f.path.strip_prefix(dir).and_then(|r| r.strip_prefix('/')) }) else { continue };
        match rest.split_once('/') {
            Some((d, _)) => {
                dirs.insert(d.to_string());
            }
            None => notes.push(f.path.clone()),
        }
    }
    let mut dirs: Vec<String> = dirs.into_iter().collect();
    dirs.sort_by_key(|d| d.to_lowercase());
    notes.sort_by_key(|n| n.to_lowercase());
    (dirs, notes)
}

fn versions(rel: &str) -> PathBuf {
    data_dir().join("versions").join(rel.replace('/', "∕"))
}

fn keep_version(rel: &str, text: &str) {
    let dir = versions(rel);
    let newest = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_string_lossy().split('.').next()?.parse::<i64>().ok()).max();
    let now = crate::store::now_ms();
    // One an hour is enough to go back to, without a copy per autosave.
    if newest.is_none_or(|n| now - n > 3_600_000) && std::fs::create_dir_all(&dir).is_ok() {
        std::fs::write(dir.join(format!("{now}.md")), text).ok();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let old = e.file_name().to_string_lossy().split('.').next().and_then(|n| n.parse::<i64>().ok()).is_some_and(|n| now - n > 60 * 86_400_000);
            if old {
                std::fs::remove_file(e.path()).ok();
            }
        }
    }
}

pub fn clean_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if "/\\:*?\"<>|#^[]".contains(c) { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_start_matches('.').chars().take(100).collect::<String>().trim().to_string();
    if t.is_empty() { "Untitled".into() } else { t }
}

pub fn front(text: &str) -> Option<&str> {
    text.strip_prefix("---\n").and_then(|r| r.split_once("\n---")).map(|x| x.0)
}

pub fn links(text: &str) -> Vec<String> {
    WIKI.captures_iter(text).map(|c| c[2].trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub fn tags(text: &str) -> Vec<String> {
    let mut v: Vec<String> = TAG.captures_iter(text).map(|c| c[1].to_string()).collect();
    v.sort();
    v.dedup();
    v
}

/// The file a `[[link]]` means: an exact path, else the shortest path with that name.
pub fn resolve<'a>(files: &'a [File], link: &str) -> Option<&'a File> {
    let l = link.trim().to_lowercase();
    let full = |f: &File| f.path.to_lowercase();
    files.iter().find(|f| full(f) == l || full(f) == format!("{l}.md")).or_else(|| {
        files
            .iter()
            .filter(|f| {
                let p = full(f);
                let name = p.rsplit('/').next().unwrap_or("").to_string();
                name == l || name == format!("{l}.md") || p.ends_with(&format!("/{l}")) || p.ends_with(&format!("/{l}.md"))
            })
            .min_by_key(|f| f.path.len())
    })
}

/// Folders before files, both by name, the way Obsidian lists them.
pub fn sort(files: &mut [File]) {
    files.sort_by_cached_key(|f| {
        let n = f.path.matches('/').count();
        f.path.split('/').enumerate().map(|(i, s)| (i == n, s.to_lowercase())).collect::<Vec<_>>()
    });
}

/// Obsidian's links and embeds as ordinary Markdown, for the reading view. Links become
/// `note:<path>` and pictures `vault:<path>`.
pub fn to_markdown(files: &[File], text: &str) -> String {
    let body = match front(text) {
        Some(f) => text[f.len() + 8..].trim_start_matches('-').trim_start_matches('\n'),
        None => text,
    };
    let enc = |p: &str| p.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29");
    let wiki = |s: &str| WIKI.replace_all(s, |c: &Captures| {
        let (to, label) = (c[2].trim(), c.get(4).map(|m| m.as_str()));
        let found = resolve(files, to);
        match found {
            Some(f) if &c[1] == "!" && is_image(&f.path) => format!("![{}](vault:{})", label.filter(|l| !l.bytes().all(|b| b.is_ascii_digit() || b == b'x')).unwrap_or(f.name()), enc(&f.path)),
            Some(f) => format!("[{}](note:{})", label.unwrap_or(to), enc(&f.path)),
            None => format!("[{}](note:?{})", label.unwrap_or(to), enc(to)),
        }
    })
    .into_owned();
    static DISK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|\s)((?:~|/Users|/Applications|/Volumes)/[^\s\[\]()<>*`]*[\w/])").unwrap());
    // Code is shown as it was written, whatever is in it.
    static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"==(\S(?:[^=]*\S)?)==").unwrap());
    // Obsidian's callouts: `> [!tip] Title` is a quote with a bold title.
    static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(\s*(?:>\s*)+)\[!([\w-]+)\][+-]?[ \t]*(.*)$").unwrap());
    let mut fence: Option<String> = None;
    let mut out = String::with_capacity(body.len() + 64);
    for line in body.split_inclusive('\n') {
        let named = (fence.is_none() && line.contains("[!")).then(|| CALL.replace(line, |c: &Captures| {
            let kind = c[2].replace('-', " ").to_lowercase();
            let kind = kind[..1].to_uppercase() + &kind[1..];
            // The blank quoted line keeps the title apart from what follows.
            if c[3].trim().is_empty() { format!("{0}**{kind}**\n{0}", &c[1]) } else { format!("{0}**{kind}: {1}**\n{0}", &c[1], c[3].trim()) }
        }));
        let line = named.as_deref().unwrap_or(line);
        let t = line.trim_start();
        let run: String = t.chars().take_while(|c| *c == '`' || *c == '~').collect();
        if let Some(f) = &fence {
            if run.starts_with(f.as_str()) {
                fence = None;
            }
            out.push_str(line);
        } else if run.len() >= 3 {
            fence = Some(run);
            out.push_str(line);
        } else {
            let mut linked = false;
            for (i, part) in line.split('`').enumerate() {
                if i > 0 && !std::mem::take(&mut linked) {
                    out.push('`');
                }
                match i % 2 {
                    0 => {
                        let t = wiki(part);
                        let t = DISK.replace_all(&t, |c: &Captures| format!("{}[{}](path:{})", &c[1], &c[2], enc(&c[2])));
                        out.push_str(&MARK.replace_all(&t, "**$1**"));
                    }
                    // A path in backticks can be clicked.
                    _ if line.matches('`').count() % 2 == 0 && is_path(part) => {
                        out.pop();
                        out.push_str(&format!("[`{part}`](path:{})", enc(part.trim())));
                        linked = true;
                    }
                    _ => out.push_str(part),
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(n: &str) -> Vault {
        let d = std::env::temp_dir().join(format!("bedroq-vault-{n}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("uni")).unwrap();
        Vault { root: d.canonicalize().unwrap() }
    }

    #[test]
    fn written_paths_lead_somewhere() {
        let f = |p: &str| File { path: p.into(), mtime: 0, size: 0 };
        let files = [f("uni/signals/week 1.md"), f("uni/plan.md"), f("Home.md")];
        let t = "see uni/plan.md, or `uni/signals/week 1.md` and ~/Documents/x.txt.";
        let at = |s: &str| path_at(t, t.find(s).unwrap() + 2);
        assert_eq!(at("uni/plan"), Some("uni/plan.md".into()));
        assert_eq!(at("uni/signals"), Some("uni/signals/week 1.md".into()));
        assert_eq!(at("~/Doc"), Some("~/Documents/x.txt".into()));
        assert_eq!(path_at("nothing here", 3), None);
        let v = v("p");
        assert_eq!(place(&v, &files, "signals/", "uni"), Some(Place::Folder("uni/signals".into())));
        assert_eq!(place(&v, &files, "uni/plan.md", "uni/signals"), Some(Place::Note("uni/plan.md".into())));
        assert_eq!(place(&v, &files, &format!("{}/Home.md", v.root.display()), ""), Some(Place::Note("Home.md".into())));
        assert_eq!(place(&v, &files, "Uni/Signals", ""), Some(Place::Folder("uni/signals".into())));
        assert_eq!(to_markdown(&files, "> [!tip] Wind\n> flies"), "> **Tip: Wind**\n> \n> flies");
        assert_eq!(to_markdown(&files, "```\n> [!tip] a\n```"), "```\n> [!tip] a\n```");
        assert_eq!(to_markdown(&files, "at ~/a_b/c."), "at [~/a_b/c](path:~/a_b/c).");
        assert_eq!(place(&v, &files, "/Users/nobody/none", ""), None);
        assert_eq!(inside(&files, ""), (vec!["uni".to_string()], vec!["Home.md".to_string()]));
        assert_eq!(inside(&files, "uni"), (vec!["signals".to_string()], vec!["uni/plan.md".to_string()]));
        assert_eq!(to_markdown(&files, "in `uni/plan.md` and `a / b`"), "in [`uni/plan.md`](path:uni/plan.md) and `a / b`");
    }

    #[test]
    fn a_change_made_elsewhere_is_never_overwritten() {
        let v = v("a");
        let Saved::Ok(h) = v.write("uni/a.md", "one", None).unwrap() else { panic!() };
        std::fs::write(v.root.join("uni/a.md"), "from the phone").unwrap();
        assert!(matches!(v.write("uni/a.md", "two", Some(&h)).unwrap(), Saved::Changed(t) if t == "from the phone"));
        assert_eq!(v.read("uni/a.md").unwrap(), "from the phone");
        assert!(matches!(v.write("uni/a.md", "x", None).unwrap(), Saved::Changed(_)), "a new note never lands on an old one");
        assert_eq!(v.fresh("uni", "a", "md"), "uni/a 2.md");
    }

    #[test]
    fn code_is_left_alone() {
        let t = "a ==key== `==b== [[x]]`\n```\n[[y]] ==z==\n```\n[[q]]";
        assert_eq!(to_markdown(&[], t), "a **key** `==b== [[x]]`\n```\n[[y]] ==z==\n```\n[q](note:?q)");
    }

    #[test]
    fn paths_stay_inside() {
        let v = v("b");
        for bad in ["../x.md", "/etc/passwd", ".obsidian/app.json", "uni/../../x", "", "uni/.hidden/x.md"] {
            assert!(v.at(bad).is_err(), "{bad}");
        }
        std::os::unix::fs::symlink("/etc", v.root.join("out")).unwrap();
        assert!(v.at("out/hosts").is_err());
        assert_eq!(clean_name("a/b: \"c\"?"), "a b c");
    }

    #[test]
    fn links_resolve_like_obsidian() {
        let v = v("c");
        for f in ["Essay.md", "uni/Essay plan.md", "uni/deep.md", "pic one.png"] {
            std::fs::write(v.root.join(f), "x").unwrap();
        }
        let fs = v.files();
        assert_eq!(resolve(&fs, "essay").unwrap().path, "Essay.md");
        assert_eq!(resolve(&fs, "uni/deep").unwrap().path, "uni/deep.md");
        assert!(resolve(&fs, "ess").is_none());
        let md = to_markdown(&fs, "---\ntags: a\n---\nsee [[deep|this]] and [[Nope]] ![[pic one.png]]");
        assert!(md.starts_with("see [this](note:uni/deep.md) and [Nope](note:?Nope) ![pic one.png](vault:"), "{md}");
        assert!(md.ends_with("pic%20one.png)"));
        assert_eq!(links("a [[B|c]] ![[d.png]] [[E#f]]"), ["B", "d.png", "E"]);
        assert_eq!(tags("#one x #two/b a#no # no"), ["one", "two/b"]);
    }

    #[test]
    fn edits_apart_merge_and_edits_together_do_not() {
        let b = "a\nb\nc\nd\ne\n";
        assert_eq!(merge(b, "A\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\nf\n").as_deref(), Some("A\nb\nc\nd\ne\nf\n"));
        assert_eq!(merge(b, "a\nb\nc\nd\nE\n", "x\na\nb\nc\nd\ne\n").as_deref(), Some("x\na\nb\nc\nd\nE\n"));
        assert_eq!(merge(b, "a\nB\nc\nd\ne\n", "a\nZ\nc\nd\ne\n"), None);
        assert_eq!(merge(b, b, "a\n").as_deref(), Some("a\n"));
        assert_eq!(merge("", "x", "x").as_deref(), Some("x"));
        assert_eq!(merge("", "x", "y"), None);
    }

    #[test]
    fn a_rename_takes_its_links_along() {
        let v = v("e");
        for f in ["Old.md", "uni/Old two.md", "x.md"] {
            std::fs::write(v.root.join(f), "x").unwrap();
        }
        let fs = v.files();
        let t = "[[Old]] [[old|this]] [[Old#Part]] ![[Old]] [[Old two]] [[nothing]]";
        assert_eq!(relink(t, &fs, "Old.md", "uni/New.md"), "[[New]] [[New|this]] [[New#Part]] ![[New]] [[Old two]] [[nothing]]");
        assert_eq!(link_at("see [[Old|x]] ok", 7), Some(("Old".into(), true)));
        assert_eq!(link_at("see https://a.b/c) ok", 9), Some(("https://a.b/c".into(), false)));
        assert_eq!(link_at("see [[Old]] ok", 1), None);
    }

    #[test]
    fn private_notes_are_private() {
        let v = v("d");
        assert!(v.private("Memory/People.md", "") && v.private("memory/health and routines.md", "") && v.private("log/2026.md", ""));
        assert_eq!(v.shut(&[File { path: "log/a.md".into(), mtime: 0, size: 0 }, File { path: "logs/a.md".into(), mtime: 0, size: 0 }]).len(), 1);
        assert!(!v.private("logistics.md", "") && !v.private("Memory/Core.md", ""));
        assert!(v.private("x.md", "---\nprivate: true\n---\nhi") && !v.private("x.md", "private: true"));
        assert!(v.hidden("x.md", "---\nagents: no\n---\nhi") && !v.private("x.md", "---\nagents: no\n---\nhi") && !v.hidden("x.md", "agents: no"));
    }
}
