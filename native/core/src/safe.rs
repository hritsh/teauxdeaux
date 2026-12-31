//! The Vault: a private journal and notes, encrypted one by one with a key that is only ever
//! in memory. The key is locked by a password, and on a Mac with Touch ID also by the Secure
//! Enclave (see `helper/main.swift`). Everything written here is ciphertext, so it syncs and
//! backs up with the rest without the hub, an agent or a stolen disk being able to read it.

use crate::store::{Store, data_dir, new_id, now_ms};
use anyhow::{Context, Result, bail};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::{Aead, Payload}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// Rows in the `pref` table, which already syncs.
const LOCK: &str = "safe-lock";
const ROW: &str = "safe:";
/// The letterbox: the key anyone may lock with, and what has been put through.
const SLOT: &str = "safe-slot";
const DROP: &str = "drop:";
/// 64 MB and three passes: about a fifth of a second here, and dear for anyone guessing.
const COST: (u32, u32) = (64 * 1024, 3);

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    /// "post", "note", "chat", "add" (something added to a post later) or "state".
    pub kind: String,
    pub title: String,
    pub day: String,
    pub url: String,
    pub tags: Vec<String>,
    pub body: String,
    /// The post this was added to.
    pub about: String,
    /// Where it came from: "ChatGPT", "me".
    pub from: String,
    /// What a post said before it was edited on Tumblr: when we noticed, and the old text.
    pub old: Vec<(i64, String)>,
    pub talk: Vec<Said>,
    pub at: i64,
    pub changed: i64,
}

/// One message of a conversation.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    pub id: String,
    pub me: bool,
    pub at: i64,
    pub text: String,
    /// On a branch that was left behind.
    pub side: bool,
    /// The post whose words are in it.
    pub post: String,
}

impl Entry {
    pub fn new(kind: &str) -> Self {
        Self { id: new_id(), kind: kind.into(), at: now_ms(), changed: now_ms(), ..Default::default() }
    }
}

pub struct Safe {
    key: Zeroizing<[u8; 32]>,
}

fn dice<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut b)?;
    Ok(b)
}

/// `name` is bound in, so one row's box cannot be passed off as another's.
fn seal(key: &[u8; 32], name: &str, plain: &[u8]) -> Result<String> {
    let nonce: [u8; 24] = dice()?;
    let c = XChaCha20Poly1305::new(key.into()).encrypt(&XNonce::from(nonce), Payload { msg: plain, aad: name.as_bytes() }).map_err(|_| anyhow::anyhow!("could not encrypt"))?;
    Ok(B64.encode([&nonce[..], &c].concat()))
}

fn unseal(key: &[u8; 32], name: &str, text: &str) -> Result<Zeroizing<Vec<u8>>> {
    let b = B64.decode(text)?;
    let (n, c) = b.split_at_checked(24).context("too short to be a box")?;
    let n: [u8; 24] = n.try_into()?;
    XChaCha20Poly1305::new(key.into()).decrypt(&XNonce::from(n), Payload { msg: c, aad: name.as_bytes() }).map(Zeroizing::new).map_err(|_| anyhow::anyhow!("the wrong key, or it was tampered with"))
}

fn stretch(password: &str, salt: &[u8], (m, t): (u32, u32)) -> Result<Zeroizing<[u8; 32]>> {
    let mut k = Zeroizing::new([0; 32]);
    let p = Params::new(m, t, 1, Some(32)).map_err(|e| anyhow::anyhow!("{e}"))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, p).hash_password_into(password.as_bytes(), salt, k.as_mut()).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(k)
}

fn lock(s: &Store) -> Option<Value> {
    serde_json::from_str(s.get("pref", LOCK, "value").ok()?.as_str()?).ok()
}

pub fn exists(s: &Store) -> bool {
    lock(s).is_some()
}

impl Safe {
    /// A new vault. Refuses if there is one: its contents would be lost.
    pub fn create(s: &mut Store, password: &str) -> Result<Self> {
        if exists(s) {
            bail!("there is a vault already");
        }
        let me = Self { key: Zeroizing::new(dice()?) };
        me.set_password(s, password)?;
        Ok(me)
    }

    pub fn set_password(&self, s: &mut Store, password: &str) -> Result<()> {
        if password.chars().count() < 8 {
            bail!("at least eight characters");
        }
        let salt: [u8; 16] = dice()?;
        let by = stretch(password, &salt, COST)?;
        let v = json!({"v": 1, "salt": B64.encode(salt), "m": COST.0, "t": COST.1, "key": seal(&by, LOCK, self.key.as_ref())?});
        s.batch("", |s| s.write("pref", LOCK, &[("value", json!(v.to_string()))]))
    }

    pub fn with_password(s: &Store, password: &str) -> Result<Self> {
        let l = lock(s).context("there is no vault yet")?;
        // Bounded, so a tampered row cannot ask for all the memory there is.
        let n = |k: &str, most: u64| l[k].as_u64().filter(|n| *n <= most).map(|n| n as u32).context("the vault's lock is damaged");
        let by = stretch(password, &B64.decode(l["salt"].as_str().unwrap_or(""))?, (n("m", 1 << 20)?, n("t", 20)?))?;
        let k = unseal(&by, LOCK, l["key"].as_str().unwrap_or("")).map_err(|_| anyhow::anyhow!("that is not the password"))?;
        Ok(Self { key: Zeroizing::new(k.as_slice().try_into()?) })
    }

    /// From the Secure Enclave's copy. A key that opens nothing here is refused.
    pub fn with_key(s: &Store, hex: &str) -> Result<Self> {
        let hex = Zeroizing::new(hex.to_string());
        let b: Zeroizing<Vec<u8>> = Zeroizing::new((0..hex.len() / 2).filter_map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect());
        let me = Self { key: Zeroizing::new(b.as_slice().try_into().context("not a key")?) };
        match rows(s)?.first() {
            Some((id, v)) => unseal(&me.key, id, v).map(|_| me),
            None => Ok(me),
        }
    }

    pub fn hex(&self) -> Zeroizing<String> {
        Zeroizing::new(self.key.iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn put(&self, s: &mut Store, e: &Entry) -> Result<()> {
        let row = format!("{ROW}{}", e.id);
        let v = seal(&self.key, &row, &Zeroizing::new(serde_json::to_vec(e)?))?;
        s.batch("", |s| s.write("pref", &row, &[("value", json!(v)), ("deleted_at", Value::Null)]))
    }

    /// The letterbox's own key comes out of the Vault's, so there is nothing more to keep.
    fn inside(&self) -> StaticSecret {
        StaticSecret::from(<[u8; 32]>::from(Sha256::new().chain_update(b"bedroq letterbox").chain_update(self.key.as_ref()).finalize()))
    }

    /// Cut the slot, so things can be put in while it is locked.
    pub fn slot(&self, s: &mut Store) -> Result<()> {
        let v = json!(B64.encode(PublicKey::from(&self.inside()).as_bytes()));
        if s.get("pref", SLOT, "value")? != v {
            s.batch("", |s| s.write("pref", SLOT, &[("value", v)]))?;
        }
        Ok(())
    }

    /// Take in what was put through the slot. Each is only cleared once it is safely inside.
    pub fn collect(&self, s: &mut Store) -> Result<usize> {
        let waiting: Vec<(String, String)> = s.conn.prepare("SELECT id,value FROM pref WHERE id>='drop:' AND id<'drop;' AND value IS NOT NULL AND deleted_at IS NULL")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let mut n = 0;
        for (row, v) in waiting {
            // One that will not open is left alone rather than lost, and does not block the rest.
            let Some(e) = v.split_once('.').and_then(|(p, b)| {
                let p: [u8; 32] = B64.decode(p).ok()?.try_into().ok()?;
                let k = shared(&self.inside(), &PublicKey::from(p), &p);
                serde_json::from_slice::<Entry>(&unseal(&k, &row, b).ok()?).ok()
            }) else { continue };
            self.put(s, &e)?;
            s.batch("", |s| s.write("pref", &row, &[("value", Value::Null), ("deleted_at", json!(now_ms()))]))?;
            n += 1;
        }
        Ok(n)
    }

    /// Everything but the pictures.
    pub fn all(&self, s: &Store) -> Result<Vec<Entry>> {
        let mut v = vec![];
        for (row, b) in rows(s)?.into_iter().filter(|r| !r.0.starts_with("safe:pic-")) {
            v.push(serde_json::from_slice(&unseal(&self.key, &row, &b).with_context(|| row.clone())?)?);
        }
        Ok(v)
    }

    pub fn delete(&self, s: &mut Store, id: &str) -> Result<()> {
        let row = format!("{ROW}{id}");
        s.batch("", |s| s.write("pref", &row, &[("value", Value::Null), ("deleted_at", json!(now_ms()))]))
    }

    /// Shrink and keep a picture; returns the name to embed it by.
    pub fn put_pic(&self, s: &mut Store, bytes: &[u8]) -> Result<String> {
        let b = Zeroizing::new(crate::reader::shrink(bytes));
        if crate::reader::sniff(&b).is_none() {
            bail!("not a picture");
        }
        let id = format!("pic-{}", new_id());
        let row = format!("{ROW}{id}");
        let v = seal(&self.key, &row, &b)?;
        s.batch("", |s| s.write("pref", &row, &[("value", json!(v))]))?;
        Ok(id)
    }

    pub fn pic(&self, s: &Store, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        if !id.starts_with("pic-") {
            bail!("not a picture");
        }
        let row = format!("{ROW}{id}");
        unseal(&self.key, &row, s.get("pref", &row, "value")?.as_str().context("that picture is gone")?)
    }
}

fn shared(mine: &StaticSecret, theirs: &PublicKey, once: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(Sha256::new().chain_update(b"bedroq drop").chain_update(once).chain_update(mine.diffie_hellman(theirs).as_bytes()).finalize().into())
}

/// Put something in a locked Vault. Nobody can take it out again without the Vault's key, this
/// app included.
pub fn drop_in(s: &mut Store, e: &Entry) -> Result<()> {
    let to = s.get("pref", SLOT, "value")?;
    let to: [u8; 32] = to.as_str().and_then(|v| B64.decode(v).ok()?.try_into().ok()).context("open the Vault once first (⌘⇧V), so it can take things in while it is locked")?;
    let mine = StaticSecret::from(dice::<32>()?);
    let once = PublicKey::from(&mine).to_bytes();
    let row = format!("{DROP}{}", e.id);
    let v = format!("{}.{}", B64.encode(once), seal(&shared(&mine, &PublicKey::from(to), &once), &row, &Zeroizing::new(serde_json::to_vec(e)?))?);
    s.batch("", |s| s.write("pref", &row, &[("value", json!(v))]))
}

fn rows(s: &Store) -> Result<Vec<(String, String)>> {
    Ok(s.conn.prepare("SELECT id,value FROM pref WHERE id>='safe:' AND id<'safe;' AND value IS NOT NULL AND deleted_at IS NULL ORDER BY id")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
}

/// This Mac's copy of the key, which only its Secure Enclave can open.
pub mod touch {
    use super::*;
    use crate::helper::Helper;

    fn path() -> std::path::PathBuf {
        data_dir().join("touch.json")
    }
    pub fn ready() -> bool {
        path().exists()
    }
    pub fn enrol(h: &mut Helper, safe: &Safe) -> Result<()> {
        let v = h.ask(json!({"op": "seal", "key": safe.hex().as_str()}))?;
        std::fs::write(path(), v["box"].to_string())?;
        Ok(())
    }
    /// Asks for a finger. A changed set of fingerprints makes this fail for good, so the
    /// copy is dropped and the password makes a new one.
    pub fn open(h: &mut Helper, why: &str) -> Result<Zeroizing<String>> {
        let b: Value = serde_json::from_slice(&std::fs::read(path())?)?;
        let v = h.ask(json!({"op": "open", "box": b, "why": why}))?;
        if v["stale"] == true {
            std::fs::remove_file(path()).ok();
            bail!("the fingerprints on this Mac changed, so it needs the password once");
        }
        Ok(Zeroizing::new(v["key"].as_str().context("no key came back")?.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_password_opens_it_and_nothing_readable_is_stored() {
        let mut s = Store::memory().unwrap();
        assert!(Safe::create(&mut s, "short").is_err() && !exists(&s));
        let a = Safe::create(&mut s, "correct horse").unwrap();
        assert!(Safe::create(&mut s, "another one").is_err(), "never replaces a vault");
        let e = Entry { title: "Blue hour".into(), body: "the lake was flat".into(), ..Entry::new("note") };
        a.put(&mut s, &e).unwrap();
        assert!(Safe::with_password(&s, "correct hors").is_err());
        let b = Safe::with_password(&s, "correct horse").unwrap();
        assert_eq!(b.all(&s).unwrap(), [e.clone()]);
        assert_eq!(Safe::with_key(&s, &a.hex()).unwrap().all(&s).unwrap().len(), 1);
        assert!(Safe::with_key(&s, &"00".repeat(32)).is_err());
        let raw: Vec<String> = s.conn.prepare("SELECT coalesce(value,'') FROM pref").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(!raw.concat().contains("lake") && !raw.concat().contains("Blue"));
        let h: i64 = s.conn.query_row("SELECT count(*) FROM history", [], |r| r.get(0)).unwrap();
        assert_eq!(h, 0, "undo keeps no copy");
        b.set_password(&mut s, "a new password").unwrap();
        assert!(Safe::with_password(&s, "correct horse").is_err() && Safe::with_password(&s, "a new password").is_ok());
        a.delete(&mut s, &e.id).unwrap();
        assert!(a.all(&s).unwrap().is_empty());
    }

    #[test]
    fn a_locked_vault_takes_things_in_and_gives_nothing_out() {
        let mut s = Store::memory().unwrap();
        let e = Entry { body: "written in the dark".into(), ..Entry::new("note") };
        assert!(drop_in(&mut s, &e).unwrap_err().to_string().contains("once first"));
        let a = Safe::create(&mut s, "correct horse").unwrap();
        a.slot(&mut s).unwrap();
        drop_in(&mut s, &e).unwrap();
        s.batch("", |s| s.write("pref", "drop:junk", &[("value", json!("not.a box"))])).unwrap();
        let raw: Vec<String> = s.conn.prepare("SELECT coalesce(value,'') FROM pref").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(!raw.concat().contains("dark"));
        // A new password is still the same Vault.
        a.set_password(&mut s, "a new password").unwrap();
        let b = Safe::with_password(&s, "a new password").unwrap();
        assert_eq!((b.collect(&mut s).unwrap(), b.collect(&mut s).unwrap()), (1, 0));
        assert_eq!(b.all(&s).unwrap(), [e]);
    }

    #[test]
    fn a_box_cannot_be_moved_or_changed() {
        let k = [7; 32];
        let x = seal(&k, "safe:a", b"hi").unwrap();
        assert_eq!(unseal(&k, "safe:a", &x).unwrap().as_slice(), b"hi");
        assert!(unseal(&k, "safe:b", &x).is_err());
        let mut b = B64.decode(&x).unwrap();
        *b.last_mut().unwrap() ^= 1;
        assert!(unseal(&k, "safe:a", &B64.encode(b)).is_err() && unseal(&k, "safe:a", "AAAA").is_err());
    }
}
