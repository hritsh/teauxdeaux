//! Turn one spoken ramble into separate things, without a model.
//!
//! Rules: only something phrased as an action becomes a task. A thought stays a note.
//! The raw transcript is always kept by the caller, so a bad split loses nothing.

use crate::parse::{Parsed, parse};
use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub kind: &'static str, // task | note | idea | research | link
    pub parsed: Parsed,
}

const VERBS: &str = "add|apply|ask|back up|backup|book|bring|build|buy|call|cancel|change|charge|check|clean|clear|collect|commit|cook|deploy|download|draft|drop|edit|email|figure out|file|fill|find|finish|fix|follow up|get|give|go|grab|help|install|invite|learn|look|mail|make|meet|merge|message|move|order|organi[sz]e|pack|pay|pick up|pick|plan|post|practice|prepare|print|push|put|read|record|register|remind|remove|renew|reply|research|respond|return|review|revise|run|schedule|sell|send|set up|setup|set|ship|shower|sign|sort|start|study|submit|swap|take|talk|tell|test|text|throw|transfer|try|turn|unsubscribe|update|upgrade|upload|visit|wash|watch|water|write";

macro_rules! re {
    ($name:ident, $src:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($src).unwrap());
    };
}
re!(FILLER, r"(?i)^(?:(?:ok(?:ay)?|um+|uh+|so|hey|also|oh|and|then|plus|yeah|well|like|actually|maybe)\b[\s,.]*)+");
re!(PREFIX, r"(?i)^(to\s?dos?|tasks?|add (?:a )?task|remind(?:er)?(?: me)?(?: to)?|buy|idea|note|jot(?: down)?|research|read later|save (?:this )?link|article)\b[\s,:.-]*");
re!(NEED, r"(?i)^(?:(?:i|we)(?:'ve| have)? (?:really |also |still |just )*(?:need|have|got|want|should|gotta|must|wanna|ought)(?: to)?|(?:i'd|i would) (?:like|love) to|i'm (?:going|gonna)(?: to)?|don't (?:let me )?forget to|remember to|need to|have to|gotta|must|should|let's|please)\s+(?:also |just |probably )*");
re!(IDEA, r"(?i)\b(?:(?:had|have|got|having) (?:an?|this|another) (?:\w+ )?idea|idea (?:for|about)|what if|would be (?:cool|nice|sick|funny))\b");
re!(IDEA_LEAD, r"(?i)^(?:i )?(?:just )?(?:had|have|got) (?:an?|this|another) (?:\w+ )?idea (?:for|about|to|of|that)?\s*");
re!(RESEARCH, r"(?i)^(?:research|look (?:into|up)|read (?:up on|about|the (?:paper|article|research))|learn about|find out)\b");
re!(ACTION, &format!(r"(?i)^(?:{VERBS})\b"));
re!(LOOSE, r"(?i)\b(?:sometime|some time|at some point|eventually|one day)(?: (?:this|next) (?:week|month|year))?\b|\b(?:this|next) (?:week|month)\b");
re!(HARD, r"(?m)[.!?;]+\s+|\n+\s*(?:[-*•]|\d+[.)])?\s*(?:\[[ x]\]\s*)?");
re!(SOFT, r"(?i),\s*(?:and\s+)?(?:then\s+|also\s+)?|\s+and\s+(?:then\s+|also\s+)?|\s+then\s+|\s+also\s+");
re!(URL, r"https?://\S+");

fn strip<'a>(re: &Regex, s: &'a str) -> (&'a str, bool) {
    match re.find(s) {
        Some(m) if m.start() == 0 && m.end() < s.len() => (s[m.end()..].trim(), true),
        _ => (s, false),
    }
}

fn starts_action(s: &str) -> bool {
    let s = strip(&FILLER, s).0;
    // A leading date is common in speech: "tomorrow I need to…", "sometime this week I want…"
    let s = strip(&LOOSE, s).0;
    let s = strip_lead_date(s);
    NEED.is_match(s) || ACTION.is_match(s) || IDEA_LEAD.is_match(s)
}

fn strip_lead_date(s: &str) -> &str {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:on |this |next )?(?:today|tonight|tomorrow(?: morning| afternoon| evening| night)?|monday|tuesday|wednesday|thursday|friday|saturday|sunday|morning|afternoon|evening|weekend))\b[\s,]*").unwrap()
    });
    strip(&LEAD, s).0
}

/// Cut a sentence at "," / "and" / "then" only where the next part starts a new action,
/// so "buy milk and eggs" stays one task and "buy milk and call mum" becomes two.
fn clauses(sentence: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut from = 0;
    for m in SOFT.find_iter(sentence) {
        if m.start() > from && starts_action(&sentence[m.end()..]) {
            out.push(sentence[from..m.start()].trim());
            from = m.end();
        }
    }
    out.push(sentence[from..].trim());
    out
}

fn tidy(s: &str) -> String {
    let s = s.trim().trim_matches(|c: char| ",.;".contains(c)).trim();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn split(text: &str, now: NaiveDateTime) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    // "todo x, y, z": an explicit command makes every part a task, no guessing.
    let text = text.trim();
    let mut forced: Option<&'static str> = None;
    for sentence in HARD.split(text) {
        let sentence = sentence.trim();
        if sentence.is_empty() {
            continue;
        }
        let mut carried: Option<NaiveDate> = None;
        for clause in clauses(sentence) {
            let (mut s, _) = strip(&FILLER, clause);
            if let Some(m) = PREFIX.captures(s) {
                let word = m[1].to_lowercase();
                let rest = s[m.get(0).unwrap().end()..].trim();
                if !rest.is_empty() {
                    let kind = match word.as_str() {
                        w if w.starts_with("idea") => "idea",
                        w if w.starts_with("note") || w.starts_with("jot") => "note",
                        "research" => "research",
                        "read later" | "article" => "link",
                        w if w.starts_with("save") => "link",
                        _ => "task",
                    };
                    // "buy" and "remind me" describe only their own clause.
                    if word != "buy" {
                        s = rest;
                        if !word.starts_with("remind") {
                            forced = Some(kind);
                        }
                    }
                    if word == "buy" || word.starts_with("remind") {
                        push(&mut out, "task", s, now, &mut carried, word == "buy");
                        continue;
                    }
                }
            }
            if let Some(k) = forced {
                push(&mut out, k, strip(&NEED, s).0, now, &mut carried, false);
                continue;
            }
            let bare = strip_lead_date(strip(&LOOSE, s).0);
            let core = strip(&NEED, bare).0;
            let kind = if IDEA.is_match(s) {
                "idea"
            } else if RESEARCH.is_match(core) {
                "research"
            } else if URL.is_match(s) && s.split_whitespace().count() <= 3 {
                "link"
            } else if NEED.is_match(bare) || ACTION.is_match(core) {
                "task"
            } else {
                "note"
            };
            push(&mut out, kind, s, now, &mut carried, false);
        }
    }
    out
}

fn push(out: &mut Vec<Piece>, kind: &'static str, s: &str, now: NaiveDateTime, carried: &mut Option<NaiveDate>, shopping: bool) {
    // Notes keep every word: a date inside a thought is part of the thought.
    if kind == "note" || kind == "link" {
        let parsed = Parsed { title: tidy(s), ..Default::default() };
        if !parsed.title.is_empty() {
            out.push(Piece { kind, parsed });
        }
        return;
    }
    let loose = LOOSE.is_match(s);
    let s = LOOSE.replace_all(s, " ");
    let mut parsed = parse(&s, now);
    let t = strip(&FILLER, &parsed.title).0;
    let t = strip(&IDEA_LEAD, strip(&NEED, t).0).0;
    parsed.title = tidy(t);
    if parsed.title.is_empty() {
        return;
    }
    if kind == "task" {
        // "Tomorrow I need to A, B and C" dates all three; "sometime" stops the carry.
        if loose {
            *carried = None;
        } else if parsed.date.is_some() {
            *carried = parsed.date;
        } else {
            parsed.date = *carried;
        }
        if shopping && !parsed.tags.iter().any(|t| t.eq_ignore_ascii_case("to-buy")) {
            parsed.tags.push("to-buy".into());
        }
    } else {
        parsed.date = None;
        parsed.time = None;
        parsed.daypart = None;
    }
    out.push(Piece { kind, parsed });
}

/// Whether a model would plausibly do better: a long ramble the rules left in few pieces.
pub fn wants_model(text: &str, pieces: &[Piece]) -> bool {
    let words = text.split_whitespace().count();
    words > 18 && (words / pieces.len().max(1) > 14)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> Vec<(String, String, String)> {
        let now = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(10, 0, 0).unwrap();
        split(t, now)
            .into_iter()
            .map(|p| (p.kind.into(), p.parsed.title, p.parsed.date.map(|d| d.to_string()).unwrap_or_default()))
            .collect()
    }
    fn row(k: &str, t: &str, d: &str) -> (String, String, String) {
        (k.into(), t.into(), d.into())
    }

    #[test]
    fn the_ramble_from_the_brief() {
        let got = s("Tomorrow I need to email my professor, check the battery on the 5c, finish that Raymarch feature, and sometime this week I want to look into the research paper I saved. Also I just had an idea for a music video using footage from my camcorder.");
        assert_eq!(
            got,
            [
                row("task", "Email my professor", "2026-12-29"),
                row("task", "Check the battery on the 5c", "2026-12-29"),
                row("task", "Finish that Raymarch feature", "2026-12-29"),
                row("research", "Look into the research paper I saved", ""),
                row("idea", "A music video using footage from my camcorder", ""),
            ]
        );
    }

    #[test]
    fn a_list_inside_one_task_is_not_split() {
        assert_eq!(s("buy milk and eggs"), [row("task", "Buy milk and eggs", "")]);
        assert_eq!(s("buy milk and call mum").len(), 2);
        assert_eq!(s("email sam and priya about the lease"), [row("task", "Email sam and priya about the lease", "")]);
    }

    #[test]
    fn thoughts_do_not_become_commitments() {
        assert_eq!(s("the light in the kitchen looked really nice on friday"), [row("note", "The light in the kitchen looked really nice on friday", "")]);
        assert_eq!(s("what if the watch showed my next task")[0].0, "idea");
    }

    #[test]
    fn explicit_prefixes_win() {
        assert_eq!(s("todo haircut"), [row("task", "Haircut", "")]);
        assert_eq!(s("idea call it moook"), [row("idea", "Call it moook", "")]);
        assert_eq!(s("remind me to charge the watch tomorrow at 9"), [row("task", "Charge the watch", "2026-12-29")]);
        assert_eq!(s("note buy milk and call mum")[0].0, "note");
    }

    #[test]
    fn bullets_split() {
        assert_eq!(s("- wash the car\n- pay rent friday\n- call mum").len(), 3);
    }

    #[test]
    fn empty_and_noise() {
        assert!(s("").is_empty());
        assert!(s("  ,.; ").is_empty());
        s("and");
    }
}
