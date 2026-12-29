//! Stage-1 capture parse: pure, synchronous, cheap enough to run on every keystroke.
//! Ported from v1's `shared/parse.ts`; behaviour is pinned by the same test cases.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use regex::{Captures, Regex};
use std::sync::LazyLock;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub date: Option<NaiveDate>,
    pub time: Option<String>,
    pub daypart: Option<String>,
    pub tags: Vec<String>,
    pub urgent: bool,
    pub important: bool,
}

const WEEKDAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const MONTHS: [&str; 12] = [
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
    "december",
];

macro_rules! re {
    ($name:ident, $src:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($src).unwrap());
    };
}
re!(TAG, r"(?:^|\s)([#@][\p{L}\p{N}_-]+)");
re!(FLAG, r"(?i)(?:^|\s)(!(?:urgent|important|urg|imp|both|u|i)|!\*|urg|imp)(?:$|[^\p{L}\p{N}])");
re!(REL, r"(?i)\b(day after tomorrow|today|tonight|tomorrow|yesterday|tmr|tmw|td|tn|tm|yd)\b");
re!(IN_N, r"(?i)\bin ([0-9]+|a|an|one|two|three|four|five|six|seven) (day|week|month)s?\b");
re!(WD, r"(?i)\b(next |this |on |coming )?(sunday|monday|tuesday|wednesday|thursday|friday|saturday|sun|mon|tue|wed|thu|fri|sat)\b");
re!(MD, r"(?i)\b(?:on )?(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\.?\s+([0-9]{1,2})(?:st|nd|rd|th)?\b");
re!(DM, r"(?i)\b(?:on )?([0-9]{1,2})(?:st|nd|rd|th)?\s+(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\b");
re!(NUMERIC, r"\b([0-9]{1,2})/([0-9]{1,2})(?:/([0-9]{2,4}))?\b");
re!(PART, r"(?i)\b(this |tomorrow |tmr )?(morning|afternoon|evening|night)\b");
re!(T12, r"(?i)\b(?:at\s+)?([0-9]{1,2})(?::([0-5][0-9]))?\s*(am|pm)\b");
re!(T24, r"(?i)\b(?:at\s+)?(0[0-9]|1[3-9]|2[0-3]):([0-5][0-9])\b");
re!(BARE, r"(?i)\b(?:at\s+([0-9]{1,2})(?::([0-5][0-9]))?|([0-9]{1,2}):([0-5][0-9]))\b");

enum Act {
    Tag(String),
    Flag { urgent: bool, important: bool },
    Date(NaiveDate, Option<&'static str>),
    Part { part: String, tomorrow: bool },
    Time(u32, u32),
    Bare(u32, u32),
}

struct Hit {
    start: usize,
    end: usize,
    priority: u8,
    act: Act,
}

/// None for look-alike letters, which the patterns let through: "ſept" is not a month.
fn month(name: &str) -> Option<u32> {
    let n = name.to_lowercase();
    MONTHS.iter().position(|m| n.get(..3) == Some(&m[..3])).map(|i| i as u32 + 1)
}

/// This year if the date is still ahead, otherwise next year.
fn next_occurrence(today: NaiveDate, m: u32, d: u32) -> Option<NaiveDate> {
    let this = NaiveDate::from_ymd_opt(today.year(), m, d);
    match this {
        Some(x) if x >= today => Some(x),
        _ => NaiveDate::from_ymd_opt(today.year() + 1, m, d),
    }
}

fn add_months(d: NaiveDate, n: u32) -> NaiveDate {
    d.checked_add_months(chrono::Months::new(n)).unwrap_or(d)
}

pub fn parse(input: &str, now: NaiveDateTime) -> Parsed {
    let today = now.date();
    let mut hits: Vec<Hit> = vec![];
    let mut hit = |start: usize, end: usize, priority: u8, act: Act| hits.push(Hit { start, end, priority, act });
    let g = |c: &Captures, i: usize| c.get(i).map(|m| m.as_str().to_string());

    // Regex consumes the leading separator, so scan forward by hand to catch neighbours.
    let mut at = 0;
    while let Some(c) = TAG.captures_at(input, at) {
        let m = c.get(1).unwrap();
        hit(m.start(), m.end(), 100, Act::Tag(m.as_str()[1..].to_string()));
        at = m.end();
    }
    at = 0;
    while let Some(c) = FLAG.captures_at(input, at) {
        let m = c.get(1).unwrap();
        let k = m.as_str().trim_start_matches('!').to_lowercase();
        let both = k == "both" || k == "*";
        hit(m.start(), m.end(), 100, Act::Flag { urgent: both || k.starts_with('u'), important: both || k.starts_with('i') });
        at = m.end();
    }
    for c in REL.captures_iter(input) {
        let m = c.get(0).unwrap();
        let (delta, part) = match m.as_str().to_lowercase().as_str() {
            "today" | "td" => (0, None),
            "tonight" | "tn" => (0, Some("night")),
            "day after tomorrow" => (2, None),
            "yesterday" | "yd" => (-1, None),
            _ => (1, None),
        };
        hit(m.start(), m.end(), 50, Act::Date(today + Duration::days(delta), part));
    }
    for c in IN_N.captures_iter(input) {
        let m = c.get(0).unwrap();
        let word = c[1].to_lowercase();
        let n: u32 = word.parse().unwrap_or_else(|_| {
            ["a", "two", "three", "four", "five", "six", "seven"].iter().position(|w| *w == word).unwrap_or(0) as u32 + 1
        });
        let d = match &c[2].to_lowercase()[..] {
            "day" => today + Duration::days(n.min(3650) as i64),
            "week" => today + Duration::days(n.min(520) as i64 * 7),
            _ => add_months(today, n.min(120)),
        };
        hit(m.start(), m.end(), 50, Act::Date(d, None));
    }
    for c in WD.captures_iter(input) {
        let m = c.get(0).unwrap();
        let name = c[2].to_lowercase();
        let Some(target) = name.get(..3).and_then(|n| WEEKDAYS.iter().position(|w| w.starts_with(n))).map(|t| t as i64) else { continue };
        let mut delta = (target - today.weekday().num_days_from_sunday() as i64 + 7) % 7;
        if g(&c, 1).is_some_and(|q| q.trim().eq_ignore_ascii_case("next")) {
            delta += 7;
        }
        // "sat", "sun", "wed", "mon" are words too: "the cat sat down" is not a date.
        if name.len() == 3 && g(&c, 1).is_none() && matches!(name.as_str(), "sat" | "sun" | "wed") {
            let before = input[..m.start()].trim_end();
            let after = input[m.end()..].trim_start();
            let edge = before.is_empty() || after.is_empty() || after.starts_with(|c: char| c.is_ascii_digit() || ",.;".contains(c)) || after.starts_with("at ");
            if !edge {
                continue;
            }
        }
        hit(m.start(), m.end(), 45, Act::Date(today + Duration::days(delta), None));
    }
    for c in MD.captures_iter(input) {
        if let Some(d) = month(&c[1]).and_then(|m| next_occurrence(today, m, c[2].parse().ok()?)) {
            let m = c.get(0).unwrap();
            hit(m.start(), m.end(), 60, Act::Date(d, None));
        }
    }
    for c in DM.captures_iter(input) {
        if let Some(d) = month(&c[2]).and_then(|m| next_occurrence(today, m, c[1].parse().ok()?)) {
            let m = c.get(0).unwrap();
            hit(m.start(), m.end(), 60, Act::Date(d, None));
        }
    }
    for c in NUMERIC.captures_iter(input) {
        let (a, b): (u32, u32) = (c[1].parse().unwrap(), c[2].parse().unwrap());
        // Month first, as v1 resolved it on this machine, unless the first number can't be one.
        let (mo, day) = if a > 12 { (b, a) } else { (a, b) };
        let date = match g(&c, 3).and_then(|y| y.parse::<i32>().ok()) {
            Some(y) => NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y }, mo, day),
            None => next_occurrence(today, mo, day),
        };
        if let Some(d) = date {
            let m = c.get(0).unwrap();
            hit(m.start(), m.end(), 60, Act::Date(d, None));
        }
    }
    for c in PART.captures_iter(input) {
        let m = c.get(0).unwrap();
        let tomorrow = g(&c, 1).is_some_and(|q| q.to_lowercase().starts_with('t') && !q.to_lowercase().starts_with("this"));
        hit(m.start(), m.end(), 55, Act::Part { part: c[2].to_lowercase(), tomorrow });
    }
    for c in T12.captures_iter(input) {
        let h: u32 = c[1].parse().unwrap();
        if h == 0 || h > 12 {
            continue;
        }
        let h = h % 12 + if c[3].eq_ignore_ascii_case("pm") { 12 } else { 0 };
        let m = c.get(0).unwrap();
        hit(m.start(), m.end(), 70, Act::Time(h, g(&c, 2).map_or(0, |x| x.parse().unwrap())));
    }
    let meridiem_follows = |end: usize| {
        let rest = input[end..].trim_start().to_lowercase();
        rest.starts_with("am") || rest.starts_with("pm") || input[end..].starts_with('/')
    };
    for c in T24.captures_iter(input) {
        let m = c.get(0).unwrap();
        if !meridiem_follows(m.end()) {
            hit(m.start(), m.end(), 70, Act::Time(c[1].parse().unwrap(), c[2].parse().unwrap()));
        }
    }
    for c in BARE.captures_iter(input) {
        let m = c.get(0).unwrap();
        let h: u32 = g(&c, 1).or(g(&c, 3)).unwrap().parse().unwrap();
        let min: u32 = g(&c, 2).or(g(&c, 4)).map_or(0, |x| x.parse().unwrap());
        if (1..=12).contains(&h) && !meridiem_follows(m.end()) {
            hit(m.start(), m.end(), 65, Act::Bare(h, min));
        }
    }

    // Highest priority wins an overlap; then dates apply before times, because "friday
    // at 6" and a bare "at 6" resolve differently.
    hits.sort_by_key(|h| (std::cmp::Reverse(h.priority), h.start));
    let mut taken: Vec<Hit> = vec![];
    for h in hits {
        if !taken.iter().any(|t| h.start < t.end && t.start < h.end) {
            taken.push(h);
        }
    }
    taken.sort_by_key(|h| h.start);

    let mut r = Parsed::default();
    for pass in [false, true] {
        for h in &taken {
            if matches!(h.act, Act::Time(..) | Act::Bare(..)) != pass {
                continue;
            }
            match &h.act {
                Act::Tag(t) => {
                    if !r.tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                        r.tags.push(t.clone())
                    }
                }
                Act::Flag { urgent, important } => {
                    r.urgent |= urgent;
                    r.important |= important;
                }
                Act::Date(d, part) => {
                    if r.date.is_none() {
                        r.date = Some(*d);
                        if let (Some(p), None) = (part, &r.daypart) {
                            r.daypart = Some(p.to_string());
                        }
                    }
                }
                Act::Part { part, tomorrow } => {
                    r.daypart.get_or_insert(part.clone());
                    r.date.get_or_insert(today + Duration::days(*tomorrow as i64));
                }
                Act::Time(hh, mm) => {
                    if r.time.is_none() {
                        r.time = Some(format!("{hh:02}:{mm:02}"));
                        r.daypart = None;
                    }
                }
                Act::Bare(raw, mm) => {
                    if r.time.is_some() {
                        continue;
                    }
                    let (am, pm) = (raw % 12, raw % 12 + 12);
                    let now_min = now.hour() * 60 + now.minute();
                    let is_today = r.date.is_none_or(|d| d == today);
                    let hh = if !is_today {
                        if (1..=7).contains(raw) { pm } else if *raw == 12 { 12 } else { am }
                    } else if am * 60 + mm > now_min || pm * 60 + mm <= now_min {
                        am
                    } else {
                        pm
                    };
                    r.time = Some(format!("{hh:02}:{mm:02}"));
                    r.daypart = None;
                    let rolled = hh * 60 + mm <= now_min;
                    r.date.get_or_insert(today + Duration::days(rolled as i64));
                }
            }
        }
    }

    let mut title = input.to_string();
    for h in taken.iter().rev() {
        title.replace_range(h.start..h.end, " ");
    }
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+([,.;:!?])").unwrap());
    r.title = PUNCT.replace_all(&title, "$1").trim_matches(|c: char| c.is_whitespace() || c == ',').to_string();
    r
}

pub fn format_time(hhmm: &str) -> String {
    let (h, m) = hhmm.split_once(':').unwrap_or((hhmm, "00"));
    let h: u32 = h.parse().unwrap_or(0);
    let h12 = if h.is_multiple_of(12) { 12 } else { h % 12 };
    let ap = if h < 12 { "am" } else { "pm" };
    if m == "00" { format!("{h12}{ap}") } else { format!("{h12}:{m}{ap}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Thursday 2026-09-03, 10:00
    fn p(s: &str) -> Parsed {
        parse(s, NaiveDate::from_ymd_opt(2026, 9, 3).unwrap().and_hms_opt(10, 0, 0).unwrap())
    }
    /// Digits and letters from other scripts look right to a careless pattern. They must be
    /// left as words, never stop the program: the hub reads whatever the watch heard.
    #[test]
    fn nothing_typed_can_stop_it() {
        for s in ["at ١٠", "١/٢", "at ５pm", "１２:３０", "in ٣ days", "ſept 4", "4 auguſt", "ſat", "ſun at 5", "99/99/9999", "0/0", "at 99:59"] {
            assert!(!p(&format!("call {s}")).title.is_empty(), "{s}");
        }
        let bits = ["at ", "in ", "٣", "５", "12", "/", ":", "pm", "am", " ", "ſ", "ep ", "at", "K", "🪁", "é", "next ", "tomorrow", "!", "#", "31 ", "feb", "days", "30"];
        let mut n: u64 = 7;
        for _ in 0..20_000 {
            let s: String = (0..6).map(|_| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); bits[(n >> 33) as usize % bits.len()] }).collect();
            p(&s);
        }
    }
    fn date(s: &str) -> String {
        p(s).date.map(|d| d.to_string()).unwrap_or_default()
    }
    fn time(s: &str) -> String {
        p(s).time.unwrap_or_default()
    }

    #[test]
    fn dates_from_the_v1_suite() {
        for (input, want) in [
            ("gym td", "2026-09-03"),
            ("gym tm", "2026-09-04"),
            ("notes yd", "2026-09-02"),
            ("tmux config", ""),
            ("tdd the parser", ""),
            ("ship it today", "2026-09-03"),
            ("tmr standup", "2026-09-04"),
            ("review in 3 days", "2026-09-06"),
            ("retro in 2 weeks", "2026-09-17"),
            ("gym fri", "2026-09-04"),
            ("gym monday", "2026-09-07"),
            ("thing thursday", "2026-09-03"),
            ("gym next friday", "2026-09-11"),
            ("gym next thursday", "2026-09-10"),
            ("gift dec 25", "2026-12-25"),
            ("gift 25 december", "2026-12-25"),
            ("gift december 25th", "2026-12-25"),
            ("sept 9 thing", "2026-09-09"),
            ("thing 12/25", "2026-12-25"),
            ("thing 12/25/2027", "2027-12-25"),
            ("thing 25/12", "2026-12-25"),
            ("taxes jan 5", "2027-01-05"),
            ("gym tomorrow morning", "2026-09-04"),
            ("the cat sat down there", ""),
        ] {
            assert_eq!(date(input), want, "{input}");
        }
    }

    #[test]
    fn times_from_the_v1_suite() {
        for (input, want) in [
            ("call bank 4pm", "16:00"),
            ("call bank at 4:30 pm", "16:30"),
            ("midnight 12am", "00:00"),
            ("noon 12pm", "12:00"),
            ("standup at 16:00", "16:00"),
            ("standup 09:30", "09:30"),
            ("call at 4", "16:00"),
            ("call at 9", "21:00"),
            ("call at 11", "11:00"),
            ("call at 10", "22:00"),
            ("call at 4:30", "16:30"),
            ("meeting friday at 6", "18:00"),
            ("flight friday at 9", "09:00"),
            ("lunch friday at 12", "12:00"),
            ("read chapter 3", ""),
        ] {
            assert_eq!(time(input), want, "{input}");
        }
        assert_eq!(date("call at 11"), "2026-09-03");
        let r = p("gym this evening at 7pm");
        assert_eq!((r.time.as_deref(), r.daypart), (Some("19:00"), None));
    }

    #[test]
    fn flags_tags_and_titles() {
        let r = p("fix the thing #work @Admin !urgent !important");
        assert_eq!((r.title.as_str(), r.tags, r.urgent, r.important), ("fix the thing", vec!["work".into(), "Admin".into()], true, true));
        assert_eq!(p("ship it urg imp"), Parsed { title: "ship it".into(), urgent: true, important: true, ..Default::default() });
        for plain in ["important meeting with sam", "book urgent care visit", "impress the client", "urge them to reply", "fix the imports"] {
            let r = p(plain);
            assert!(!r.urgent && !r.important && r.title == plain, "{plain}");
        }
        assert_eq!(p("Call the bank tomorrow at 4pm #finance !urgent").title, "Call the bank");
        assert_eq!(p("call mum tonight").daypart.as_deref(), Some("night"));
        assert_eq!(p("a #one #two").tags, ["one", "two"]);
        assert_eq!(p("").title, "");
    }

    #[test]
    fn unicode_and_absurd_numbers_do_not_panic() {
        for s in ["café 🌅 tomorrow at 4 #überblick", "in 99999 days", "99/99 at 77", "feb 31 party", "İ urg"] {
            p(s);
        }
    }
}
