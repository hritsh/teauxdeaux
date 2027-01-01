//! `tdx`, also installed as `bedroq`: everything the app can do to your data, for scripts, Raymarch, Hermes and Pi.

mod serve;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::Read;
use tdx_core::{helper::Helper, hub::Hub, index::Index, model::*, vault::{self, Saved, Vault}, parse::{self, Parsed}, poke, reader, split::{self, Piece}, store::{Store, data_dir, new_id}, tumblr, v1};

const HELP: &str = "tdx (or bedroq): your tasks and notes from the terminal

  add <text>                 one task: \"call mum tm 4pm #personal !imp\"
  capture [text|-]           split a ramble into tasks, notes and ideas
  keep <reel-id>             save or move a reel: JSON on stdin with to (inbox, moodboard,
                             both, note, gone), title, body, url, when, picture (a file)
  resplit <capture> --pieces J   replace an untouched capture's pieces
      --source <name> --id <retry-id> --pieces <json>
  now                        what to do now (and the running timer)
  go [task]                  bring the app up, on one item if named
  sticky                     a little window for a new note, in the space you are in
  running                    just the title on the timer, or nothing
  list [today|tomorrow|week|late|soon|space|inbox|important|doing|ideas|research|docs|all|
        <date>|<list>]       soon is what the Space calls due soon
  find <words>               search task titles and notes
  search <words>             search tasks and the whole vault, by words and meaning
  read <note>                print a note from the vault, by path or name
  save <path> [--append]     write stdin to a new note, or onto the end of one
  show <task>                one item in full, as Markdown
  done|open|drop <task>      complete, reopen, won't do
  start <task> | stop        focus timer; start also moves it to Doing
  stage <task> <later|next|doing|waiting>
  when <task> <date|none>    \"when essay friday 3pm\"
  flag <task> <urgent|important|both|none>
  tag <task> <list>
  rename <task> <title>      note <task> <text to append>
  sub <task> <title>         add a subtask, with a day if it says one
  into <task> <other>        snap a task into another as its subtask; out <task> pulls it out
  space <task> [off]         put a task on the Space, or take it off; list space shows it
  delete <task>
  pad [text]                 print the scratchpad, or append a line
  import <file.md|-|clip>    save a document to read later
  undo | redo | history
  lists
  sync | hub <url>           sync now; point this Mac at the hub (token on stdin)
  tumblr <blog>              connect a blog to the app's Vault: its key on stdin, and for a
                             private blog the secret on a second line
  import-v1 [db]             copy the old database in (read-only, repeatable)
  backup <file>              consistent copy of the database
  serve [port]               run the hub
  ticktick                   run one TickTick sync here and report

<task> is an id, or words from the title of an open task. Add --json for JSON,
--as <name> to label who made the change in the undo history.";

struct Args {
    pos: Vec<String>,
    json: bool,
    opts: Vec<(String, String)>,
}

impl Args {
    fn parse() -> Self {
        let mut a = Args { pos: vec![], json: false, opts: vec![] };
        let mut it = std::env::args().skip(1);
        while let Some(x) = it.next() {
            match x.as_str() {
                "--json" => a.json = true,
                "--append" => a.opts.push(("append".into(), String::new())),
                "--source" | "--id" | "--pieces" | "--as" | "--title" => a.opts.push((x[2..].into(), it.next().unwrap_or_default())),
                "--" => a.pos.extend(it.by_ref()),
                _ => a.pos.push(x),
            }
        }
        a
    }
    fn opt(&self, k: &str) -> Option<&str> {
        self.opts.iter().find(|o| o.0 == k).map(|o| o.1.as_str())
    }
    fn rest(&self, n: usize) -> String {
        self.pos.get(n..).unwrap_or(&[]).join(" ")
    }
}

static PRIVATE_HIDDEN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Agents (`--as pi`) never see private items, whichever command they use.
fn load(s: &Store) -> Result<Board> {
    let mut b = Board::load(s)?;
    if PRIVATE_HIDDEN.get() == Some(&true) {
        b.hide_private();
    }
    Ok(b)
}

fn stdin() -> Result<String> {
    let mut s = String::new();
    std::io::stdin().take(20 << 20).read_to_string(&mut s)?;
    Ok(s)
}

/// An id, else the best title match among open items. Ambiguity is an error, not a guess.
fn resolve(b: &Board, q: &str) -> Result<String> {
    if b.items.contains_key(q) {
        return Ok(q.into());
    }
    let q = q.to_lowercase();
    if q.trim().is_empty() {
        bail!("which task?");
    }
    let all = |open: bool| {
        let mut v: Vec<&Item> = b.items.values().filter(|i| i.open() == open && q.split_whitespace().all(|w| i.title.to_lowercase().contains(w))).collect();
        if let Some(x) = v.iter().find(|i| i.title.to_lowercase() == q) {
            v = vec![x];
        }
        v
    };
    let mut hits = all(true);
    if hits.is_empty() {
        hits = all(false);
        hits.sort_by_key(|i| std::cmp::Reverse(i.closed_at));
        hits.truncate(1);
    }
    match hits.as_slice() {
        [] => bail!("nothing matches \"{q}\""),
        [i] => Ok(i.id.clone()),
        many => bail!("\"{q}\" matches {}:\n{}", many.len(), many.iter().take(8).map(|i| format!("  {}  {}", i.id, i.title)).collect::<Vec<_>>().join("\n")),
    }
}

fn row(b: &Board, i: &Item) -> Value {
    json!({
        "id": i.id, "kind": i.kind, "title": i.title, "status": i.status, "date": i.due_date, "time": i.due_time, "daypart": i.daypart,
        "deadline": i.deadline, "urgent": i.urgent, "important": i.important, "stage": b.stage(i, &today()),
        "lists": b.tags(&i.id).iter().map(|l| l.name.clone()).collect::<Vec<_>>(), "late_since": i.overdue_since,
        "focus_minutes": b.focus_ms(&i.id) / 60_000, "has_notes": !i.body.is_empty(),
        "heat": hot(i), "space": b.placed(&i.id, SPACE).is_some(), "parent": i.parent_id.as_ref().and_then(|p| b.item(p)).map(|p| p.title.clone()),
        "subtasks": b.children.get(&i.id).map(|k| k.iter().filter_map(|c| b.item(c)).map(|c| json!({"id": c.id, "kind": c.kind, "title": c.title, "status": c.status, "date": c.due_date, "time": c.due_time, "late_since": c.overdue_since, "heat": hot(c)})).collect::<Vec<_>>()),
    })
}

/// How pressing it is, in the words the watch and Hermes get: the colours of the Space.
fn hot(i: &Item) -> &'static str {
    match heat(i, now_local()).0 { Heat::Late => "late", Heat::Soon => "soon", Heat::Today => "today", Heat::Tomorrow => "tomorrow", Heat::Week => "week", Heat::Far => "later", Heat::None => "none" }
}

/// A line, and its subtasks under it.
fn block(b: &Board, i: &Item) -> String {
    std::iter::once(line(b, i)).chain(b.children.get(&i.id).into_iter().flatten().filter_map(|c| b.item(c)).map(|c| format!("    {}", line(b, c)))).collect::<Vec<_>>().join("\n")
}

fn line(b: &Board, i: &Item) -> String {
    let t = today();
    let mark = match (i.kind.as_str(), i.status.as_str()) {
        ("task", "open") => "○",
        ("task", "done") => "●",
        ("task", _) => "–",
        ("idea", _) => "✦",
        ("research", _) => "?",
        _ => "·",
    };
    let mut meta = vec![];
    if let Some(s) = &i.overdue_since {
        meta.push(format!("late {}d", late_days(s, &t)));
    }
    if let Some(d) = i.due_date.as_deref().filter(|d| *d != t) {
        meta.push(short_date(d, &t));
    }
    if let Some(x) = &i.due_time {
        meta.push(parse::format_time(x));
    } else if let Some(p) = &i.daypart {
        meta.push(p.clone());
    }
    meta.extend(b.tags(&i.id).iter().map(|l| format!("#{}", l.name)));
    format!("{mark} {}{}{}", i.title, if i.badge().is_empty() { String::new() } else { format!(" {}", i.badge()) }, if meta.is_empty() { String::new() } else { format!("  [{}]", meta.join(" · ")) })
}

fn view<'a>(b: &'a Board, what: &str) -> Result<Vec<&'a Item>> {
    let t = today();
    let on = |c: &str, id: &str| b.cards(c, id).iter().map(|p| &b.items[&p.item_id]).collect::<Vec<_>>();
    let kind = |k: &str| {
        let mut v: Vec<&Item> = b.items.values().filter(|i| i.kind == k && i.open()).collect();
        v.sort_by_key(|i| std::cmp::Reverse(i.created_at));
        v
    };
    let day = |n: i64| (now_local().date() + chrono::Duration::days(n)).to_string();
    Ok(match what {
        "" | "today" => on(DAY, &t),
        "tomorrow" => on(DAY, &day(1)),
        "week" => (0..7).flat_map(|n| on(DAY, &day(n))).collect(),
        "late" => on(DAY, &t).into_iter().filter(|i| i.open() && i.overdue_since.is_some()).collect(),
        "inbox" => on(TRAY, INBOX),
        "important" => on(IMPORTANT, ""),
        "doing" | "next" | "waiting" | "later" => b.column(what, &t),
        "space" => {
            let mut v: Vec<&Placement> = b.places.iter().filter(|p| p.ctype == SPACE && b.items[&p.item_id].open()).collect();
            v.sort_by(|p, q| p.y.total_cmp(&q.y).then(p.x.total_cmp(&q.x)));
            v.into_iter().map(|p| &b.items[&p.item_id]).collect()
        }
        "soon" => {
            let now = now_local();
            let mut v: Vec<(Heat, &Item)> = b.items.values().filter(|i| i.is_task() && i.open()).map(|i| (heat(i, now).0, i)).filter(|x| x.0 <= Heat::Tomorrow).collect();
            v.sort_by_key(|(h, i)| (*h, i.due_date.clone(), i.minute(), i.created_at));
            v.into_iter().map(|x| x.1).collect()
        }
        "ideas" => kind("idea"),
        "research" => kind("research"),
        "docs" => kind("doc"),
        "all" => {
            let mut v: Vec<&Item> = b.items.values().filter(|i| i.is_task() && i.open() && i.parent_id.is_none()).collect();
            v.sort_by_key(|i| (i.due_date.clone().unwrap_or("9".into()), i.minute(), i.created_at));
            v
        }
        d if d.parse::<chrono::NaiveDate>().is_ok() => on(DAY, d),
        l => {
            let l = l.trim_start_matches('#').to_lowercase();
            let Some(x) = b.lists.iter().find(|x| x.name.to_lowercase() == l) else { bail!("no view or list called \"{l}\"") };
            on(LIST, &x.id)
        }
    })
}

fn main() {
    // Die quietly when piped into `head`, like any other Unix tool.
    unsafe { libc::signal(libc::SIGPIPE, if std::env::args().nth(1).as_deref() == Some("serve") { libc::SIG_IGN } else { libc::SIG_DFL }) };
    if let Err(e) = run() {
        eprintln!("tdx: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let a = Args::parse();
    let cmd = a.pos.first().map(String::as_str).unwrap_or("help");
    if matches!(cmd, "help" | "-h" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    if cmd == "serve" {
        return serve::run(a.pos.get(1).map(|p| p.parse()).transpose()?.unwrap_or(7879));
    }
    let mut s = Store::open_default()?;
    s.ensure_defaults()?;
    if std::env::var_os("TZ").is_none()
        && let Some(z) = s.get("pref", "tz", "value")?.as_str()
    {
        // Still single-threaded, so this is sound. See `Store::now_there`.
        unsafe { std::env::set_var("TZ", z) };
    }
    if let Some(who) = a.opt("as") {
        s.actor = who.into();
    }
    let before = s.seq()?;
    PRIVATE_HIDDEN.set(a.opt("as").is_some_and(|w| w != "me")).ok();
    let out = act(&mut s, &a, cmd)?;
    match out {
        Value::String(t) if !a.json => println!("{t}"),
        Value::Null if !a.json => {}
        v => println!("{}", if a.json { v.to_string() } else { serde_json::to_string_pretty(&v)? }),
    }
    if s.seq()? != before && cmd != "sync" {
        poke::poke();
        // Reach the hub without making the caller wait for the network.
        if Hub::configured().is_some() && !poke::tell_app("sync") {
            use std::process::{Command, Stdio};
            Command::new(std::env::current_exe()?).args(["sync"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
        }
    }
    Ok(())
}

fn act(s: &mut Store, a: &Args, cmd: &str) -> Result<Value> {
    let words = a.rest(1);
    let show = |s: &Store, id: &str| -> Result<Value> {
        let b = load(s)?;
        let i = b.item(id).context("gone")?;
        Ok(if a.json { row(&b, i) } else { json!(line(&b, i)) })
    };
    // Commands of the form `<verb> <task words>`.
    let one = |s: &Store| -> Result<String> { resolve(&load(s)?, &words) };
    // Commands of the form `<verb> <task> <argument>`: quote the task when it has spaces.
    let two = |s: &Store| -> Result<(String, String)> {
        let q = a.pos.get(1).context("which task?")?;
        Ok((resolve(&load(s)?, q)?, a.rest(2)))
    };
    Ok(match cmd {
        "add" => {
            let p = parse::parse(&words, now_local());
            if p.title.is_empty() {
                bail!("nothing to add");
            }
            let id = s.add("task", &p, a.opt("source").unwrap_or("cli"))?;
            show(s, &id)?
        }
        "capture" => {
            let text = if words.is_empty() || words == "-" { stdin()? } else { words.clone() };
            if text.trim().is_empty() {
                bail!("nothing to capture");
            }
            let id = a.opt("id").map(String::from).unwrap_or_else(new_id);
            let src = a.opt("source").unwrap_or("cli");
            let ids = match a.opt("pieces") {
                Some(j) => s.capture_as(&id, text.trim(), src, &pieces(j)?)?,
                None => s.capture(&id, text.trim(), src, now_local())?,
            };
            let b = load(s)?;
            let v: Vec<&Item> = ids.iter().filter_map(|i| b.item(i)).collect();
            if a.json { json!({"id": id, "hard": a.opt("pieces").is_none() && split::wants_model(text.trim(), &split::split(text.trim(), now_local())), "items": v.iter().map(|i| row(&b, i)).collect::<Vec<_>>()}) } else { json!(v.iter().map(|i| line(&b, i)).collect::<Vec<_>>().join("\n")) }
        }
        "keep" => {
            let id = a.pos.get(1).context("which reel?")?;
            let mut v: Value = serde_json::from_str(&stdin()?).context("keep wants JSON on stdin")?;
            if let Some(p) = v["picture"].as_str() {
                let bytes = std::fs::read(p).with_context(|| format!("reading {p}"))?;
                v["image"] = json!(reader::save_blob(&reader::shrink(&bytes))?);
            }
            let when = parse::parse(v["when"].as_str().unwrap_or(""), now_local());
            tdx_core::reels::keep(s, id, &v, a.opt("source").unwrap_or("instagram"), when)?;
            if v["to"] == "gone" { json!("gone") } else { show(s, id)? }
        }
        "running" => {
            let b = load(s)?;
            json!(b.running.as_ref().and_then(|r| b.item(&r.0)).map(|i| i.title.clone()).unwrap_or_default())
        }
        "go" => {
            let msg = if words.is_empty() { "show".into() } else { format!("open {}", one(s)?) };
            for n in 0..40 {
                if poke::tell_app(&msg) {
                    // Only Launch Services may bring another app to the front.
                    std::process::Command::new("/usr/bin/open").args(["-b", "com.hritish.bedroq"]).status().ok();
                    return Ok(Value::Null);
                }
                if n == 0 {
                    std::process::Command::new("/usr/bin/open").args(["-b", "com.hritish.bedroq"]).status().ok();
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            bail!("the app did not open")
        }
        "sticky" => {
            for n in 0..40 {
                if poke::tell_app("sticky") {
                    return Ok(Value::Null);
                }
                if n == 0 {
                    std::process::Command::new("/usr/bin/open").args(["-g", "-b", "com.hritish.bedroq"]).status().ok();
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            bail!("the app did not open")
        }
        "resplit" => {
            let id = a.pos.get(1).context("which capture?")?;
            match s.resplit(id, &pieces(a.opt("pieces").context("--pieces is needed")?)?)? {
                Some(ids) => json!(format!("split into {}", ids.len())),
                None => json!("left alone: already changed by hand"),
            }
        }
        "now" => {
            s.rollover(&today())?;
            let b = load(s)?;
            let t = today();
            let left = b.cards(DAY, &t).iter().filter(|p| b.items[&p.item_id].open()).count();
            match b.now(&t) {
                Some(i) => {
                    let run = b.running.as_ref().is_some_and(|r| r.0 == i.id);
                    if a.json {
                        json!({"title": i.title, "id": i.id, "running": run, "since": b.running.as_ref().map(|r| r.1), "focus_ms": b.focus_ms(&i.id), "left": left, "inbox": b.cards(TRAY, INBOX).len()})
                    } else {
                        json!(format!("{}{}{}", if run { "▶ " } else { "" }, i.title, if run { format!("  {}", clock(b.focus_ms(&i.id))) } else { String::new() }))
                    }
                }
                None if a.json => json!({"title": null, "running": false, "left": 0, "inbox": b.cards(TRAY, INBOX).len()}),
                None => json!("nothing left today"),
            }
        }
        "list" | "find" => {
            if cmd == "list" {
                s.rollover(&today())?;
            }
            let b = load(s)?;
            let v = if cmd == "find" { search(&b, &words) } else { view(&b, words.trim())? };
            if a.json { json!(v.iter().map(|i| row(&b, i)).collect::<Vec<_>>()) } else if v.is_empty() { json!("nothing here") } else { json!(v.iter().map(|i| if cmd == "list" { block(&b, i) } else { line(&b, i) }).collect::<Vec<_>>().join("\n")) }
        }
        "search" => {
            if words.trim().is_empty() {
                bail!("search for what?");
            }
            let mut x = Index::open()?;
            // The whole board, or private items would drop out of the index.
            x.refresh(Vault::open().as_ref(), &Board::load(s)?)?;
            let near = Helper::start().and_then(|mut h| h.embed(&[words.clone()]).ok()).and_then(|v| v.into_iter().next());
            let v = x.search(&words, near.as_deref(), PRIVATE_HIDDEN.get() == Some(&true), 10)?;
            if a.json {
                json!(v.iter().map(|h| json!({"at": h.key, "title": h.title, "heading": h.heading, "text": h.text})).collect::<Vec<_>>())
            } else if v.is_empty() {
                json!("nothing found")
            } else {
                json!(v.iter().map(|h| format!("{}{}\n  {}\n  {}", h.title, if h.heading.is_empty() { String::new() } else { format!(" > {}", h.heading) }, h.key, h.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect::<String>())).collect::<Vec<_>>().join("\n\n"))
            }
        }
        "read" => {
            let v = Vault::open().context("no vault on this Mac")?;
            let files = v.files();
            let f = files.iter().find(|f| f.path == words).or_else(|| vault::resolve(&files, &words)).with_context(|| format!("no note called \"{words}\""))?;
            let t = v.read(&f.path)?;
            if PRIVATE_HIDDEN.get() == Some(&true) && v.hidden(&f.path, &t) {
                bail!("that note is private");
            }
            json!(t)
        }
        "save" => {
            let v = Vault::open().context("no vault on this Mac")?;
            let mut to = words.trim().to_string();
            if vault::ext(&to) != "md" {
                to += ".md";
            }
            let (text, agent) = (stdin()?, PRIVATE_HIDDEN.get() == Some(&true));
            let old = if a.opt("append").is_some() { Some(v.read(&to)?) } else { None };
            if agent && v.hidden(&to, old.as_deref().unwrap_or(&text)) {
                bail!("that place is private");
            }
            let (new, was) = match &old {
                Some(o) => (format!("{}\n\n{}\n", o.trim_end(), text.trim()), Some(vault::hash(o))),
                None => (text, None),
            };
            match v.write(&to, &new, was.as_deref())? {
                Saved::Ok(_) => json!(format!("saved {to}")),
                Saved::Changed(_) if old.is_none() => bail!("{to} already exists; use --append or another name"),
                Saved::Changed(_) => bail!("{to} changed while saving; try again"),
            }
        }
        "tumblr" => {
            let t = stdin()?;
            let mut l = t.lines().map(str::trim).filter(|l| !l.is_empty());
            tumblr::setup(&words, l.next().context("the key goes on stdin")?, l.next())?;
            json!("connected; posts come in when the Vault is opened")
        }
        "lists" => {
            let b = load(s)?;
            json!(b.lists.iter().map(|l| format!("{}{}", l.emoji.clone().map(|e| e + " ").unwrap_or_default(), l.name)).collect::<Vec<_>>().join("\n"))
        }
        "show" => {
            let id = one(s)?;
            let b = load(s)?;
            let i = b.item(&id).unwrap();
            if a.json {
                let mut v = row(&b, i);
                v["body"] = json!(i.body);
                v["source"] = json!(i.source);
                v["raw_capture"] = s.conn.query_row("SELECT text FROM capture WHERE id=(SELECT capture_id FROM item WHERE id=?1)", [&id], |r| r.get::<_, String>(0)).map(Value::from).unwrap_or(Value::Null);
                v
            } else {
                json!(reader::export(i))
            }
        }
        "done" | "open" | "drop" => {
            let id = one(s)?;
            s.set_status(&id, match cmd { "done" => "done", "open" => "open", _ => "wont_do" })?;
            show(s, &id)?
        }
        "delete" => {
            let id = one(s)?;
            let v = show(s, &id)?;
            s.delete(&id)?;
            if a.json { v } else { json!(format!("deleted: {}  (tdx undo brings it back)", v.as_str().unwrap_or(""))) }
        }
        "start" => {
            let id = one(s)?;
            s.batch("start", |s| {
                s.set_stage(&id, "doing", None)?;
                s.start_timer(&id)
            })?;
            show(s, &id)?
        }
        "stop" => match s.stop_timer()? {
            Some(id) => {
                let b = load(s)?;
                json!(format!("stopped: {} ({})", b.item(&id).map_or("?", |i| &i.title), clock(b.focus_ms(&id))))
            }
            None => json!("no timer running"),
        },
        "stage" => {
            let (id, st) = two(s)?;
            s.set_stage(&id, &st, None)?;
            show(s, &id)?
        }
        "when" => {
            let (id, w) = two(s)?;
            if ["none", "never", "clear"].contains(&w.as_str()) {
                s.schedule(&id, None, None, None)?;
            } else {
                let p = parse::parse(&w, now_local());
                let date = w.parse::<chrono::NaiveDate>().ok().or(p.date).with_context(|| format!("\"{w}\" is not a date I know"))?;
                s.schedule(&id, Some(&date.to_string()), p.time.as_deref(), p.daypart.as_deref())?;
            }
            show(s, &id)?
        }
        "flag" => {
            let (id, f) = two(s)?;
            let (u, i) = match f.as_str() {
                "urgent" => (true, false),
                "important" => (false, true),
                "both" => (true, true),
                "none" => (false, false),
                _ => bail!("urgent, important, both or none"),
            };
            s.set_flags(&id, u, i)?;
            show(s, &id)?
        }
        "tag" => {
            let (id, t) = two(s)?;
            s.tag(&id, &t)?;
            show(s, &id)?
        }
        "rename" => {
            let (id, t) = two(s)?;
            if t.trim().is_empty() {
                bail!("a task needs a title");
            }
            s.edit(&id, "rename", &[("title", json!(t.trim()))])?;
            show(s, &id)?
        }
        "note" => {
            let (id, t) = two(s)?;
            let old = s.get("item", &id, "body")?.as_str().unwrap_or("").to_string();
            s.edit(&id, "note", &[("body", json!(if old.is_empty() { t } else { format!("{old}\n\n{t}") }))])?;
            show(s, &id)?
        }
        "sub" => {
            let (id, t) = two(s)?;
            s.add_sub(&id, &t)?;
            show(s, &id)?
        }
        "into" => {
            let (id, t) = two(s)?;
            let to = resolve(&load(s)?, &t)?;
            s.nest(&id, &to, usize::MAX)?;
            show(s, &to)?
        }
        "out" => {
            let id = one(s)?;
            s.pull_out(&id)?;
            show(s, &id)?
        }
        "space" => {
            let (q, off) = match words.strip_suffix(" off") { Some(q) => (q.to_string(), true), None => (words.clone(), false) };
            let id = resolve(&load(s)?, &q)?;
            if off { s.space_out(&id)? } else { s.space_add(&id)? }
            show(s, &id)?
        }
        "pad" => {
            if words.is_empty() {
                return Ok(json!(s.pad()?));
            }
            let old = s.pad()?;
            s.set_pad(&format!("{}{}{words}\n", old, if old.is_empty() || old.ends_with('\n') { "" } else { "\n" }))?;
            Value::Null
        }
        "import" => {
            let (md, base) = match words.as_str() {
                "" => bail!("a file, - for stdin, or clip for the clipboard"),
                "-" => (stdin()?, None),
                "clip" => (reader::clipboard()?, None),
                f => {
                    let p = std::path::absolute(f)?;
                    let t = std::fs::read_to_string(&p).with_context(|| format!("reading {f}"))?;
                    (if f.ends_with(".html") { reader::from_html(&t)? } else { t }, p.parent().map(|p| p.to_path_buf()))
                }
            };
            let r = reader::import(s, &md, a.opt("title"), base.as_deref(), None)?;
            if a.json {
                json!({"id": r.id, "title": r.title, "words": r.words, "lost_diagrams": r.lost_diagrams, "missing_images": r.missing_images})
            } else {
                let mut m = format!("saved: {} ({} words)", r.title, r.words);
                if r.lost_diagrams > 0 {
                    m += &format!("\n{} diagram(s) were already lost in the copy; ChatGPT's Copy button keeps them", r.lost_diagrams);
                }
                if r.missing_images > 0 {
                    m += &format!("\n{} image(s) could not be saved", r.missing_images);
                }
                json!(m)
            }
        }
        "undo" => json!(s.undo()?.map_or("nothing to undo".into(), |l| format!("undid: {l}"))),
        "redo" => json!(s.redo()?.map_or("nothing to redo".into(), |l| format!("redid: {l}"))),
        "history" => json!(s.history(20)?.iter().map(|h| format!("{}  {}  {}", chrono::DateTime::from_timestamp_millis(h.at).unwrap_or_default().with_timezone(&chrono::Local).format("%d %b %H:%M"), h.actor, h.label)).collect::<Vec<_>>().join("\n")),
        "import-v1" => {
            let p = if words.is_empty() { v1::default_path() } else { words.clone().into() };
            let r = v1::import(s, &p)?;
            json!(format!("copied {} items, {} placements, {} lists; {} were already here", r.items, r.placements, r.lists, r.skipped))
        }
        "backup" => {
            if words.is_empty() {
                bail!("where to?");
            }
            s.backup(std::path::Path::new(&words))?;
            json!(format!("saved {words}"))
        }
        "hub" => {
            use std::os::unix::fs::OpenOptionsExt;
            if !words.starts_with("http") {
                bail!("tdx hub https://… (token on stdin)");
            }
            let t = stdin()?;
            let h = Hub::new(&words, &t);
            let r = h.sync(s).context("not saved: could not sync with it")?;
            std::fs::write(data_dir().join("hub.url"), &words)?;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(data_dir().join("hub.token"))?;
            std::io::Write::write_all(&mut f, t.trim().as_bytes())?;
            json!(format!("connected; sent {}, received {}", r.sent, r.received))
        }
        "sync" => {
            let h = Hub::configured().context("no hub set; see `tdx hub`")?;
            let r = h.sync(s)?;
            if r.received > 0 {
                poke::poke();
            }
            json!(format!("sent {}, received {}", r.sent, r.received))
        }
        "ticktick" => {
            let t = std::fs::read_to_string(data_dir().join("ticktick.token")).context("no TickTick token on this machine")?;
            let r = serve::tick(s, &t);
            tdx_core::ticktick::last_error(s, &r);
            json!(r?)
        }
        _ => bail!("unknown command \"{cmd}\"; try `tdx help`"),
    })
}

fn search<'a>(b: &'a Board, q: &str) -> Vec<&'a Item> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
    let mut v: Vec<(usize, &Item)> = b
        .items
        .values()
        .filter_map(|i| {
            let (t, y) = (i.title.to_lowercase(), i.body.to_lowercase());
            words.iter().all(|w| t.contains(w) || y.contains(w)).then(|| (words.iter().filter(|w| t.contains(*w)).count(), i))
        })
        .collect();
    v.sort_by_key(|(n, i)| (std::cmp::Reverse(*n), !i.open(), std::cmp::Reverse(i.updated_at)));
    v.into_iter().map(|x| x.1).take(40).collect()
}

/// An agent that split the ramble itself hands over the result; dates still go through
/// our parser, so "friday" means the same thing everywhere.
fn pieces(j: &str) -> Result<Vec<Piece>> {
    let v: Vec<Value> = serde_json::from_str(j).context("--pieces wants a JSON array")?;
    v.iter()
        .map(|p| {
            let title = p["title"].as_str().context("every piece needs a title")?.trim();
            let kind = ["task", "note", "idea", "research", "link"].into_iter().find(|k| p["kind"].as_str().unwrap_or("task") == *k).context("kind is task, note, idea, research or link")?;
            let when = parse::parse(p["when"].as_str().unwrap_or(""), now_local());
            Ok(Piece {
                kind,
                parsed: Parsed {
                    title: title.into(),
                    date: p["when"].as_str().and_then(|w| w.parse().ok()).or(when.date),
                    time: when.time,
                    daypart: when.daypart,
                    tags: p["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect(),
                    urgent: p["urgent"] == json!(true),
                    important: p["important"] == json!(true),
                },
            })
        })
        .collect()
}
