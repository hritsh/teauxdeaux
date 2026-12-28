//! Two-way sync with one TickTick list, so the phone widget can tick things off.
//!
//! Runs on the hub only. Each linked task keeps the last state both sides agreed on; a
//! field changed on one side moves to the other, and layout never leaves teauxdeaux.
//! Ticking on the phone always wins. Other TickTick lists are never read or written.

use crate::{model::*, parse::Parsed, store::{Store, now_ms}};
use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const LIST: &str = "teauxdeaux";

/// The fields both sides share, in teauxdeaux's terms.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Snap {
    pub title: String,
    pub body: String,
    pub date: Option<String>,
    pub time: Option<String>,
    pub priority: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Remote {
    Open(Snap, i64),
    Done,
    Gone,
}

pub trait Api {
    fn open_tasks(&mut self) -> Result<Vec<(String, Snap, i64)>>;
    fn get(&mut self, id: &str) -> Result<Remote>;
    fn create(&mut self, s: &Snap) -> Result<String>;
    fn update(&mut self, id: &str, s: &Snap) -> Result<()>;
    fn complete(&mut self, id: &str) -> Result<()>;
    fn delete(&mut self, id: &str) -> Result<()>;
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Report {
    pub created: usize,
    pub updated: usize,
    pub completed: usize,
    pub deleted: usize,
    pub pulled: usize,
    pub ticked: usize,
}

fn priority(urgent: bool, important: bool) -> i64 {
    match (urgent, important) {
        (true, true) => 5,
        (false, true) => 3,
        (true, false) => 1,
        _ => 0,
    }
}

fn snap(i: &Item) -> Snap {
    Snap { title: i.title.trim().into(), body: i.body.trim().into(), date: i.due_date.clone(), time: i.due_time.clone().filter(|_| i.due_date.is_some()), priority: priority(i.urgent, i.important) }
}

pub fn sync(s: &mut Store, api: &mut dyn Api) -> Result<Report> {
    let mut rep = Report::default();
    let was = std::mem::replace(&mut s.actor, "ticktick".into());
    let r = run(s, api, &mut rep);
    s.actor = was;
    r.map(|_| rep)
}

fn link(s: &Store, item: &str, tt: &str, sn: &Snap) -> Result<()> {
    s.conn.execute("INSERT INTO tt_link VALUES(?1,?2,?3) ON CONFLICT(item_id) DO UPDATE SET tt_id=?2, snap=?3", (item, tt, serde_json::to_string(sn)?))?;
    Ok(())
}

fn unlink(s: &Store, item: &str) -> Result<()> {
    s.conn.execute("DELETE FROM tt_link WHERE item_id=?1", [item])?;
    Ok(())
}

fn run(s: &mut Store, api: &mut dyn Api, rep: &mut Report) -> Result<()> {
    let remote = api.open_tasks()?;
    let links: Vec<(String, String, Snap)> = s
        .conn
        .prepare("SELECT item_id,tt_id,snap FROM tt_link")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .map(|r| r.map_err(Into::into).and_then(|(a, b, c)| Ok((a, b, serde_json::from_str(&c)?))))
        .collect::<Result<_>>()?;
    let by_id: HashMap<&str, (&Snap, i64)> = remote.iter().map(|(id, sn, m)| (id.as_str(), (sn, *m))).collect();
    let board = Board::load(s)?;

    // Look at everything that vanished before acting on any of it: an outage that hides
    // the list must not be read as "the phone deleted forty tasks".
    let mut vanished = vec![];
    for (item, tt, _) in links.iter().filter(|l| !by_id.contains_key(l.1.as_str())) {
        vanished.push((item, tt, api.get(tt)?));
    }
    let gone = vanished.iter().filter(|v| v.2 == Remote::Gone).count();
    if gone > 5 && gone * 2 > links.len() {
        bail!("{gone} of {} linked tasks are missing from TickTick; stopping instead of deleting them", links.len());
    }
    for (item, _, state) in vanished {
        match state {
            Remote::Done => {
                if board.item(item).is_some_and(|i| i.open()) {
                    s.set_status(item, "done")?;
                    rep.ticked += 1;
                }
                unlink(s, item)?;
            }
            Remote::Gone => {
                if board.item(item).is_some_and(|i| i.open()) {
                    s.delete(item)?;
                    rep.pulled += 1;
                }
                unlink(s, item)?;
            }
            // Open but not listed: moved to another list on the phone. Hands off.
            Remote::Open(..) => {}
        }
    }

    for (item, tt, base) in links.iter().filter(|l| by_id.contains_key(l.1.as_str())) {
        let (theirs, modified) = by_id[tt.as_str()];
        let Some(i) = board.item(item).filter(|i| !board.is_private(i)) else {
            api.delete(tt)?;
            unlink(s, item)?;
            rep.deleted += 1;
            continue;
        };
        if !i.open() {
            if i.status == "done" { api.complete(tt)? } else { api.delete(tt)? }
            unlink(s, item)?;
            rep.completed += 1;
            continue;
        }
        let ours = snap(i);
        let newer = modified > i.updated_at;
        let merged = merge(base, &ours, theirs, newer);
        if merged != ours {
            pull(s, item, &ours, &merged)?;
            rep.pulled += 1;
        }
        if merged != *theirs {
            api.update(tt, &merged)?;
            rep.updated += 1;
        }
        if merged != *base {
            link(s, item, tt, &merged)?;
        }
    }

    // New here, or new there. A create whose reply got lost shows up as an unlinked twin.
    let linked: Vec<&str> = links.iter().map(|l| l.1.as_str()).collect();
    let mut strangers: Vec<&(String, Snap, i64)> = remote.iter().filter(|r| !linked.contains(&r.0.as_str())).collect();
    let mut fresh: Vec<&Item> = board
        .items
        .values()
        .filter(|i| i.is_task() && i.open() && i.parent_id.is_none() && !i.title.trim().is_empty() && !board.is_private(i))
        .filter(|i| !links.iter().any(|l| l.0 == i.id))
        .collect();
    fresh.sort_by_key(|i| (i.created_at, i.id.clone()));
    for i in fresh {
        let ours = snap(i);
        if let Some(n) = strangers.iter().position(|r| r.1.title == ours.title && r.1.date == ours.date) {
            link(s, &i.id, &strangers.remove(n).0, &ours)?;
            continue;
        }
        let tt = api.create(&ours)?;
        link(s, &i.id, &tt, &ours)?;
        rep.created += 1;
    }
    for (tt, sn, _) in strangers {
        let p = Parsed { title: sn.title.clone(), date: sn.date.as_deref().and_then(|d| d.parse().ok()), time: sn.time.clone(), urgent: matches!(sn.priority, 1 | 5), important: matches!(sn.priority, 3 | 5), ..Default::default() };
        let id = s.add("task", &p, "ticktick")?;
        if !sn.body.is_empty() {
            s.edit(&id, "notes", &[("body", json!(sn.body))])?;
        }
        link(s, &id, tt, sn)?;
        rep.pulled += 1;
    }
    Ok(())
}

/// Field by field: whoever changed it since we last agreed wins; if both did, the newer edit.
fn merge(base: &Snap, ours: &Snap, theirs: &Snap, theirs_newer: bool) -> Snap {
    fn pick<T: PartialEq + Clone>(b: &T, o: &T, t: &T, newer: bool) -> T {
        if o == b || (t != b && newer) { t.clone() } else { o.clone() }
    }
    let when = pick(&(base.date.clone(), base.time.clone()), &(ours.date.clone(), ours.time.clone()), &(theirs.date.clone(), theirs.time.clone()), theirs_newer);
    Snap {
        title: pick(&base.title, &ours.title, &theirs.title, theirs_newer),
        body: pick(&base.body, &ours.body, &theirs.body, theirs_newer),
        date: when.0,
        time: when.1,
        priority: pick(&base.priority, &ours.priority, &theirs.priority, theirs_newer),
    }
}

fn pull(s: &mut Store, id: &str, ours: &Snap, to: &Snap) -> Result<()> {
    s.batch("edit", |s| {
        s.edit(id, "edit", &[("title", json!(to.title)), ("body", json!(to.body))])?;
        if (&ours.date, &ours.time) != (&to.date, &to.time) {
            s.schedule(id, to.date.as_deref(), to.time.as_deref(), None)?;
        }
        if ours.priority != to.priority {
            s.set_flags(id, matches!(to.priority, 1 | 5), matches!(to.priority, 3 | 5))?;
        }
        Ok(())
    })
}

// ---- HTTP ---------------------------------------------------------------------------

pub struct Http {
    token: String,
    project: String,
    tz: Tz,
}

const BASE: &str = "https://api.ticktick.com/open/v1";

impl Http {
    /// Finds the "teauxdeaux" list, or makes it. No other list is touched.
    pub fn connect(token: &str, tz: Tz) -> Result<Self> {
        let mut h = Self { token: token.trim().into(), project: String::new(), tz };
        let all = h.call("GET", "/project", None)?;
        let found = all.as_array().into_iter().flatten().find(|p| p["name"] == LIST && p["closed"] != json!(true)).and_then(|p| p["id"].as_str());
        h.project = match found {
            Some(id) => id.into(),
            None => h.call("POST", "/project", Some(json!({"name": LIST, "kind": "TASK"})))?["id"].as_str().ok_or_else(|| anyhow!("TickTick did not return a list id"))?.into(),
        };
        Ok(h)
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let r = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(30)).build().request(method, &format!("{BASE}{path}")).set("Authorization", &format!("Bearer {}", self.token));
        let res = match body {
            Some(b) => r.send_json(b),
            None => r.call(),
        };
        match res {
            Ok(r) => {
                let t = r.into_string()?;
                Ok(if t.trim().is_empty() { Value::Null } else { serde_json::from_str(&t)? })
            }
            Err(ureq::Error::Status(401, _)) => bail!("TickTick refused the token"),
            Err(ureq::Error::Status(404, _)) => Ok(json!({"missing": true})),
            Err(ureq::Error::Status(c, _)) => bail!("TickTick answered {c} to {method} {}", path.split('/').nth(1).unwrap_or("")),
            Err(ureq::Error::Transport(t)) => bail!("TickTick unreachable ({})", t.kind()),
        }
    }

    fn body(&self, s: &Snap) -> Value {
        let mut v = json!({"projectId": self.project, "title": s.title, "content": s.body, "priority": s.priority, "timeZone": self.tz.name()});
        let (due, all_day) = to_wire(s.date.as_deref(), s.time.as_deref(), self.tz);
        v["dueDate"] = json!(due);
        v["startDate"] = json!(due);
        v["isAllDay"] = json!(all_day);
        if s.time.is_some() {
            v["reminders"] = json!(["TRIGGER:PT0S"]);
        }
        v
    }
}

/// A day is midnight in the task's own zone, so reading it back in that zone gives the
/// same day from Dubai or Chicago. A time keeps its wall clock the same way.
fn to_wire(date: Option<&str>, time: Option<&str>, tz: Tz) -> (Option<String>, bool) {
    let Some(d) = date.and_then(|d| d.parse::<NaiveDate>().ok()) else { return (None, false) };
    let t = time.and_then(|t| chrono::NaiveTime::parse_from_str(t, "%H:%M").ok());
    let at = d.and_time(t.unwrap_or_default());
    // A clock change can skip an hour; the first moment after it is close enough.
    let z = tz.from_local_datetime(&at).earliest().or_else(|| tz.from_local_datetime(&(at + chrono::Duration::hours(1))).earliest());
    (z.map(|z| z.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%S+0000").to_string()), t.is_none())
}

fn from_wire(v: &Value, fallback: Tz) -> (Snap, i64) {
    let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let when = |k: &str| DateTime::parse_from_str(v[k].as_str().unwrap_or(""), "%Y-%m-%dT%H:%M:%S%.f%z").ok();
    let tz: Tz = v["timeZone"].as_str().and_then(|t| t.parse().ok()).unwrap_or(fallback);
    let local: Option<NaiveDateTime> = when("startDate").or_else(|| when("dueDate")).map(|d| d.with_timezone(&tz).naive_local());
    let all_day = v["isAllDay"].as_bool().unwrap_or(false);
    let body = if v["kind"] == "CHECKLIST" { s("desc") } else { s("content") };
    let sn = Snap {
        title: s("title"),
        body,
        date: local.map(|d| d.date().to_string()),
        time: local.filter(|_| !all_day).map(|d| d.format("%H:%M").to_string()),
        priority: v["priority"].as_i64().unwrap_or(0),
    };
    (sn, when("modifiedTime").map_or(0, |d| d.timestamp_millis()))
}

impl Api for Http {
    fn open_tasks(&mut self) -> Result<Vec<(String, Snap, i64)>> {
        let v = self.call("GET", &format!("/project/{}/data", self.project), None)?;
        let Some(tasks) = v["tasks"].as_array() else { bail!("TickTick returned no task list") };
        Ok(tasks
            .iter()
            .filter(|t| t["status"].as_i64().unwrap_or(0) == 0 && t["parentId"].is_null())
            .filter_map(|t| {
                let (s, m) = from_wire(t, self.tz);
                Some((t["id"].as_str()?.to_string(), s, m))
            })
            .collect())
    }
    fn get(&mut self, id: &str) -> Result<Remote> {
        let v = self.call("GET", &format!("/project/{}/task/{id}", self.project), None)?;
        if v.is_null() || v["missing"] == json!(true) {
            return Ok(Remote::Gone);
        }
        Ok(match v["status"].as_i64().unwrap_or(0) {
            0 => {
                let (s, m) = from_wire(&v, self.tz);
                Remote::Open(s, m)
            }
            _ => Remote::Done,
        })
    }
    fn create(&mut self, s: &Snap) -> Result<String> {
        self.call("POST", "/task", Some(self.body(s)))?["id"].as_str().map(String::from).ok_or_else(|| anyhow!("TickTick did not return a task id"))
    }
    fn update(&mut self, id: &str, s: &Snap) -> Result<()> {
        let mut b = self.body(s);
        b["id"] = json!(id);
        self.call("POST", &format!("/task/{id}"), Some(b)).map(|_| ())
    }
    fn complete(&mut self, id: &str) -> Result<()> {
        self.call("POST", &format!("/project/{}/task/{id}/complete", self.project), None).map(|_| ())
    }
    fn delete(&mut self, id: &str) -> Result<()> {
        self.call("DELETE", &format!("/project/{}/task/{id}", self.project), None).map(|_| ())
    }
}

pub fn last_error(s: &Store, r: &Result<Report>) {
    let v = match r {
        Ok(r) => json!({"at": now_ms(), "ok": r}),
        Err(e) => json!({"at": now_ms(), "error": e.to_string()}),
    };
    s.set_meta("ticktick", &v.to_string()).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        open: HashMap<String, (Snap, i64)>,
        done: Vec<String>,
        n: usize,
    }
    impl Api for Fake {
        fn open_tasks(&mut self) -> Result<Vec<(String, Snap, i64)>> {
            Ok(self.open.iter().map(|(k, v)| (k.clone(), v.0.clone(), v.1)).collect())
        }
        fn get(&mut self, id: &str) -> Result<Remote> {
            Ok(if self.done.iter().any(|d| d == id) { Remote::Done } else { Remote::Gone })
        }
        fn create(&mut self, s: &Snap) -> Result<String> {
            self.n += 1;
            self.open.insert(format!("t{}", self.n), (s.clone(), 0));
            Ok(format!("t{}", self.n))
        }
        fn update(&mut self, id: &str, s: &Snap) -> Result<()> {
            self.open.insert(id.into(), (s.clone(), 0));
            Ok(())
        }
        fn complete(&mut self, id: &str) -> Result<()> {
            self.open.remove(id);
            self.done.push(id.into());
            Ok(())
        }
        fn delete(&mut self, id: &str) -> Result<()> {
            self.open.remove(id);
            Ok(())
        }
    }

    fn setup(titles: &[&str]) -> (Store, Fake, Vec<String>) {
        let mut s = Store::memory().unwrap();
        s.ensure_defaults().unwrap();
        let ids = titles.iter().map(|t| s.add("task", &Parsed { title: t.to_string(), ..Default::default() }, "x").unwrap()).collect();
        let mut f = Fake::default();
        assert_eq!(sync(&mut s, &mut f).unwrap().created, titles.len());
        (s, f, ids)
    }

    #[test]
    fn ticking_on_the_phone_comes_back() {
        let (mut s, mut f, ids) = setup(&["a"]);
        f.complete("t1").unwrap();
        assert_eq!(sync(&mut s, &mut f).unwrap().ticked, 1);
        assert_eq!(s.get("item", &ids[0], "status").unwrap(), json!("done"));
        assert_eq!(sync(&mut s, &mut f).unwrap(), Report::default(), "settles");
        // Reopening here makes a new phone task rather than relying on un-completing.
        s.set_status(&ids[0], "open").unwrap();
        assert_eq!(sync(&mut s, &mut f).unwrap().created, 1);
    }

    #[test]
    fn edits_on_both_sides_merge_and_layout_stays() {
        let (mut s, mut f, ids) = setup(&["a"]);
        s.schedule(&ids[0], Some("2030-01-02"), None, None).unwrap();
        s.set_span(&ids[0], "2030-01-02", 3).unwrap();
        f.open.get_mut("t1").unwrap().0.title = "a, from phone".into();
        sync(&mut s, &mut f).unwrap();
        assert_eq!(s.get("item", &ids[0], "title").unwrap(), json!("a, from phone"));
        assert_eq!(f.open["t1"].0.date.as_deref(), Some("2030-01-02"));
        assert_eq!(s.get("placement", &place_id(&ids[0], DAY, "2030-01-02"), "span").unwrap(), json!(3));
        assert_eq!(sync(&mut s, &mut f).unwrap(), Report::default());
    }

    #[test]
    fn done_here_completes_there_and_notes_or_private_never_leave() {
        let (mut s, mut f, ids) = setup(&["a", "b"]);
        s.set_status(&ids[0], "done").unwrap();
        s.edit(&ids[1], "private", &[("private", json!(1))]).unwrap();
        s.add("idea", &Parsed { title: "thought".into(), ..Default::default() }, "x").unwrap();
        sync(&mut s, &mut f).unwrap();
        assert!(f.open.is_empty() && f.done == ["t1"]);
    }

    #[test]
    fn lost_reply_does_not_duplicate_and_an_outage_does_not_delete() {
        let (mut s, mut f, _) = setup(&["a", "b", "c", "d", "e", "f", "g"]);
        s.conn.execute("DELETE FROM tt_link WHERE tt_id='t1'", []).unwrap();
        assert_eq!(sync(&mut s, &mut f).unwrap().created, 0);
        f.open.clear();
        assert!(sync(&mut s, &mut f).is_err());
        assert_eq!(Board::load(&s).unwrap().items.len(), 7);
    }

    #[test]
    fn added_on_the_phone_lands_here() {
        let (mut s, mut f, _) = setup(&[]);
        f.create(&Snap { title: "from phone".into(), date: Some("2030-01-02".into()), priority: 5, ..Default::default() }).unwrap();
        sync(&mut s, &mut f).unwrap();
        let b = Board::load(&s).unwrap();
        assert_eq!(b.cards(DAY, "2030-01-02").len(), 1);
        assert_eq!(b.cards(IMPORTANT, "").len(), 1);
    }

    #[test]
    fn days_do_not_shift_between_dubai_and_chicago() {
        for tz in [chrono_tz::Asia::Dubai, chrono_tz::America::Chicago] {
            for (d, t) in [("2030-01-02", None), ("2030-01-02", Some("00:30")), ("2030-07-04", Some("23:45"))] {
                let (w, all) = to_wire(Some(d), t, tz);
                let v = json!({"title":"x","dueDate":w,"startDate":w,"isAllDay":all,"timeZone":tz.name()});
                for reader in [chrono_tz::Asia::Dubai, chrono_tz::America::Chicago] {
                    let (s, _) = from_wire(&v, reader);
                    assert_eq!((s.date.as_deref(), s.time.as_deref()), (Some(d), t));
                }
            }
        }
    }
}
