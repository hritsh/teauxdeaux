//! Your Obsidian vault, edited in place. The same files Obsidian and LiveSync use, so there
//! is one copy of every note. Three promises: never write over a change made elsewhere,
//! keep the old version of anything overwritten, never leave the vault folder.

use crate::{reader, store::data_dir};
use anyhow::{Context, Result, bail};
use regex::{Captures, Regex};
use sha2::{Digest, Sha256};
use std::{path::{Component, Path, PathBuf}, sync::LazyLock, time::UNIX_EPOCH};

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

    /// True for anything an agent on someone else's computer must not read.
    pub fn private(&self, rel: &str, text: &str) -> bool {
        let list = std::fs::read_to_string(data_dir().join("private.txt")).unwrap_or(PRIVATE.into());
        let low = rel.to_lowercase();
        list.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty() && !l.starts_with('#')).any(|l| low == l || low.starts_with(&format!("{}/", l.trim_end_matches('/'))))
            || front(text).is_some_and(|f| f.lines().any(|l| matches!(l.split_once(':').map(|(k, v)| (k.trim(), v.trim())), Some(("private" | "fingerprint-lock", "true" | "yes")))))
    }
}

fn keep_version(rel: &str, text: &str) {
    let dir = data_dir().join("versions").join(rel.replace('/', "∕"));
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

/// Obsidian's links and embeds as ordinary Markdown, for the reading view. Links become
/// `note:<path>` and pictures the full path of the file.
pub fn to_markdown(v: &Vault, files: &[File], text: &str) -> String {
    let body = match front(text) {
        Some(f) => text[f.len() + 8..].trim_start_matches('-').trim_start_matches('\n'),
        None => text,
    };
    let enc = |p: &str| p.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29");
    WIKI.replace_all(body, |c: &Captures| {
        let (to, label) = (c[2].trim(), c.get(4).map(|m| m.as_str()));
        let found = resolve(files, to);
        match found {
            Some(f) if &c[1] == "!" && is_image(&f.path) => format!("![{}]({})", f.name(), enc(&v.root.join(&f.path).to_string_lossy())),
            Some(f) => format!("[{}](note:{})", label.unwrap_or(to), enc(&f.path)),
            None => format!("[{}](note:?{})", label.unwrap_or(to), enc(to)),
        }
    })
    .into_owned()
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
        let md = to_markdown(&v, &fs, "---\ntags: a\n---\nsee [[deep|this]] and [[Nope]] ![[pic one.png]]");
        assert!(md.starts_with("see [this](note:uni/deep.md) and [Nope](note:?Nope) ![pic one.png]("), "{md}");
        assert!(md.ends_with("pic%20one.png)"));
        assert_eq!(links("a [[B|c]] ![[d.png]] [[E#f]]"), ["B", "d.png", "E"]);
        assert_eq!(tags("#one x #two/b a#no # no"), ["one", "two/b"]);
    }

    #[test]
    fn private_notes_are_private() {
        let v = v("d");
        assert!(v.private("Memory/People.md", "") && v.private("memory/health and routines.md", "") && v.private("log/2026.md", ""));
        assert!(!v.private("logistics.md", "") && !v.private("Memory/Core.md", ""));
        assert!(v.private("x.md", "---\nprivate: true\n---\nhi") && !v.private("x.md", "private: true"));
    }
}
