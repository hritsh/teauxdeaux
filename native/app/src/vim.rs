//! Enough vim for notes: normal, insert and visual modes, counts, operators with motions
//! and text objects, repeat. Pure: it is given the text and the cursor and says what to
//! change, so it can be tested without a window.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    Line,
}

#[derive(Default, Debug, PartialEq, Clone)]
pub struct Out {
    pub edit: Option<(Range<usize>, String)>,
    /// Cursor, or a selection in visual mode, in the text after the edit.
    pub to: Option<Range<usize>>,
    pub undo: bool,
    pub redo: bool,
    pub find: bool,
}

#[derive(Default)]
pub struct Vim {
    pub mode: Mode,
    count: String,
    op: Option<char>,
    opn: usize,
    /// First key of a two-key command: g, f, t, F, T, r, i, a, z.
    pre: Option<char>,
    anchor: usize,
    /// The moving end of a visual selection, which the editor cannot tell us.
    head: Option<usize>,
    pub yank: (String, bool),
    last: Vec<String>,
    now: Vec<String>,
    seek: Option<(char, char)>,
    replaying: bool,
}

fn next(t: &str, i: usize) -> usize {
    t[i..].chars().next().map_or(i, |c| i + c.len_utf8())
}
fn prev(t: &str, i: usize) -> usize {
    t[..i].chars().next_back().map_or(0, |c| i - c.len_utf8())
}
fn bol(t: &str, i: usize) -> usize {
    t[..i].rfind('\n').map_or(0, |x| x + 1)
}
fn eol(t: &str, i: usize) -> usize {
    t[i..].find('\n').map_or(t.len(), |x| i + x)
}
fn first(t: &str, i: usize) -> usize {
    let b = bol(t, i);
    b + t[b..eol(t, i)].len() - t[b..eol(t, i)].trim_start().len()
}
fn kind(c: char) -> u8 {
    if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' { 1 } else { 2 }
}
fn at(t: &str, i: usize) -> Option<char> {
    t[i..].chars().next()
}
fn word(t: &str, mut i: usize) -> usize {
    let k = at(t, i).map_or(0, kind);
    while k != 0 && at(t, i).is_some_and(|c| kind(c) == k) {
        i = next(t, i);
    }
    while at(t, i).is_some_and(|c| kind(c) == 0) {
        i = next(t, i);
    }
    i
}
fn back(t: &str, mut i: usize) -> usize {
    while i > 0 && at(t, prev(t, i)).is_some_and(|c| kind(c) == 0) {
        i = prev(t, i);
    }
    let k = if i > 0 { at(t, prev(t, i)).map_or(0, kind) } else { 0 };
    while i > 0 && at(t, prev(t, i)).is_some_and(|c| kind(c) == k) {
        i = prev(t, i);
    }
    i
}
fn end(t: &str, i: usize) -> usize {
    let mut i = next(t, i);
    while at(t, i).is_some_and(|c| kind(c) == 0) {
        i = next(t, i);
    }
    let k = at(t, i).map_or(0, kind);
    while at(t, next(t, i)).is_some_and(|c| kind(c) == k) && next(t, i) < t.len() {
        i = next(t, i);
    }
    i.min(t.len())
}
/// Up or down `n` lines, keeping the column.
fn lines(t: &str, i: usize, n: i64) -> usize {
    let col = t[bol(t, i)..i].chars().count();
    let mut b = bol(t, i);
    for _ in 0..n.abs() {
        if n > 0 {
            let e = eol(t, b);
            if e == t.len() {
                break;
            }
            b = e + 1;
        } else if b == 0 {
            break;
        } else {
            b = bol(t, b - 1);
        }
    }
    t[b..eol(t, b)].char_indices().nth(col).map_or(eol(t, b), |x| b + x.0)
}

impl Vim {
    /// `None` means the key is not vim's and the editor should have it.
    pub fn key(&mut self, k: &str, t: &str, cur: usize) -> Option<Out> {
        let cur = cur.min(t.len());
        if self.mode == Mode::Insert {
            if !self.replaying {
                self.now.push(k.into());
            }
            if k != "escape" && k != "ctrl-[" {
                return None;
            }
            self.mode = Mode::Normal;
            self.last = std::mem::take(&mut self.now);
            let c = if cur > bol(t, cur) { prev(t, cur) } else { cur };
            return Some(Out { to: Some(c..c), ..Default::default() });
        }
        if k == "escape" || k == "ctrl-[" {
            let was = self.mode != Mode::Normal || self.op.is_some() || self.pre.is_some() || !self.count.is_empty();
            self.reset();
            // A second escape leaves the editor.
            return if was { self.mode = Mode::Normal; Some(Out { to: Some(cur..cur), ..Default::default() }) } else { None };
        }
        if k.starts_with("cmd-") || (k.starts_with("ctrl-") && !["ctrl-r", "ctrl-d", "ctrl-u"].contains(&k)) {
            return None;
        }
        self.now.push(k.into());
        let r = self.normal(k, t, cur);
        if r.edit.is_some() && matches!(self.mode, Mode::Visual | Mode::Line) {
            self.mode = Mode::Normal;
        }
        if self.op.is_none() && self.pre.is_none() && self.count.is_empty() && self.mode == Mode::Normal {
            let keys = std::mem::take(&mut self.now);
            // Only what changed the text is worth repeating.
            if r.edit.is_some() && k != "." && !["u", "ctrl-r"].contains(&k) {
                self.last = keys;
            }
        }
        Some(r)
    }

    fn reset(&mut self) {
        self.count.clear();
        (self.op, self.pre, self.opn) = (None, None, 0);
        self.now.clear();
    }

    fn insert(&mut self, at: usize) -> Out {
        self.mode = Mode::Insert;
        Out { to: Some(at..at), ..Default::default() }
    }

    fn normal(&mut self, k: &str, t: &str, cur: usize) -> Out {
        let none = Out::default();
        let mut cs = k.chars();
        let c = match (cs.next(), cs.next()) {
            (Some(c), None) => c,
            _ => match k {
                "space" => ' ',
                "enter" | "down" => 'j',
                "up" => 'k',
                "left" | "backspace" => 'h',
                "right" => 'l',
                "ctrl-r" => return { self.reset(); Out { redo: true, ..none } },
                "ctrl-d" | "ctrl-u" => {
                    let c = lines(t, cur, if k == "ctrl-d" { 15 } else { -15 });
                    return self.moved(c, cur);
                }
                _ => return none,
            },
        };
        if let Some(p) = self.pre.take() {
            return self.second(p, c, t, cur);
        }
        if c.is_ascii_digit() && (c != '0' || !self.count.is_empty()) {
            self.count.push(c);
            return none;
        }
        if "gftFTrz".contains(c) || (self.op.is_some() || self.mode != Mode::Normal) && "ia".contains(c) {
            self.pre = Some(c);
            return none;
        }
        let given = std::mem::take(&mut self.count).parse::<usize>().ok();
        let n = given.unwrap_or(1).min(9999) * self.opn.max(1);
        // Motions: (where, takes the last character too, whole lines)
        let many = |f: fn(&str, usize) -> usize| (0..n).fold(cur, |i, _| f(t, i));
        let m = match c {
            'h' => Some(((0..n).fold(cur, |i, _| if i > bol(t, i) { prev(t, i) } else { i }), false, false)),
            'l' | ' ' => Some(((0..n).fold(cur, |i, _| if i < eol(t, i) { next(t, i) } else { i }), false, false)),
            'j' => Some((lines(t, cur, n as i64), false, true)),
            'k' => Some((lines(t, cur, -(n as i64)), false, true)),
            'w' => {
                let to = many(word);
                // `cw` stops at the word's end, and `dw` never eats the line break.
                Some(if self.op == Some('c') && at(t, cur).is_some_and(|c| kind(c) != 0) { ((0..n).fold(cur, |i, x| if x == 0 && next(t, i) < t.len() && at(t, next(t, i)).is_some_and(|d| kind(d) != kind(at(t, i).unwrap())) || next(t, i) >= t.len() { i } else { end(t, i) }), true, false) } else if self.op.is_some() && n == 1 { (to.min(eol(t, cur).max(cur)), false, false) } else { (to, false, false) })
            }
            'b' => Some((many(back), false, false)),
            'e' => Some((many(end), true, false)),
            '0' => Some((bol(t, cur), false, false)),
            '^' | '_' => Some((first(t, cur), false, false)),
            '$' => Some((eol(t, cur), false, false)),
            'G' => Some((given.map_or(first(t, t.len()), |n| lines(t, 0, n as i64 - 1)), false, true)),
            '}' => Some(((0..n).fold(cur, |i, _| t[i..].char_indices().skip(1).find(|(x, _)| t[i + x..].starts_with("\n\n")).map_or(t.len(), |(x, _)| i + x + 1)), false, false)),
            '{' => Some(((0..n).fold(cur, |i, _| t[..prev(t, i)].rfind("\n\n").map_or(0, |x| x + 1)), false, false)),
            ';' | ',' => self.seek.and_then(|(d, c2)| {
                let d = if c == ',' { if d.is_lowercase() { d.to_ascii_uppercase() } else { d.to_ascii_lowercase() } } else { d };
                seek(t, cur, d, c2, n).map(|i| (i, d.is_lowercase(), false))
            }),
            _ => None,
        };
        if let Some((to, incl, line)) = m {
            return self.motion(t, cur, to, incl, line);
        }
        let visual = self.mode != Mode::Normal;
        let sel = self.selected(t, cur);
        if let Some(o) = self.op {
            // The operator again means whole lines: dd, yy, cc, >>.
            let r = if c == o { let b = bol(t, cur); self.operate(o, t, b..eol(t, lines(t, cur, n as i64 - 1)), true, cur) } else { none };
            self.op = None;
            self.opn = 0;
            return r;
        }
        match c {
            'd' | 'c' | 'y' | '>' | '<' if !visual => {
                (self.op, self.opn) = (Some(c), given.unwrap_or(1));
                none
            }
            'd' | 'x' | 'c' | 's' | 'y' | '>' | '<' if visual => {
                let line = self.mode == Mode::Line;
                self.mode = Mode::Normal;
                self.operate(match c { 'x' => 'd', 's' => 'c', c => c }, t, sel, line, cur)
            }
            'v' | 'V' => {
                let want = if c == 'v' { Mode::Visual } else { Mode::Line };
                if self.mode == want {
                    self.mode = Mode::Normal;
                    return Out { to: Some(cur..cur), ..none };
                }
                if !visual {
                    self.anchor = cur;
                }
                self.mode = want;
                Out { to: Some(self.selected(t, cur)), ..none }
            }
            'i' => self.insert(cur),
            'I' => self.insert(first(t, cur)),
            'a' => self.insert(if cur < eol(t, cur) { next(t, cur) } else { cur }),
            'A' => self.insert(eol(t, cur)),
            'o' | 'O' => {
                // A new list item continues the list.
                let l = &t[bol(t, cur)..eol(t, cur)];
                let lead = lead(l);
                let p = if c == 'o' { eol(t, cur) } else { bol(t, cur) };
                self.mode = Mode::Insert;
                let (s, to) = if c == 'o' { (format!("\n{lead}"), p + 1 + lead.len()) } else { (format!("{lead}\n"), p + lead.len()) };
                Out { edit: Some((p..p, s)), to: Some(to..to), ..none }
            }
            'x' | 'X' | 's' => {
                let r = if c == 'X' { (0..n).fold(cur, |i, _| if i > bol(t, i) { prev(t, i) } else { i })..cur } else { cur..(0..n).fold(cur, |i, _| if i < eol(t, i) { next(t, i) } else { i }) };
                self.operate(if c == 's' { 'c' } else { 'd' }, t, r, false, cur)
            }
            'D' | 'C' => self.operate(c.to_ascii_lowercase(), t, cur..eol(t, cur), false, cur),
            'Y' => self.operate('y', t, bol(t, cur)..eol(t, cur), true, cur),
            'S' => self.operate('c', t, bol(t, cur)..eol(t, cur), true, cur),
            'p' | 'P' => {
                let (y, line) = self.yank.clone();
                if y.is_empty() {
                    return none;
                }
                let y = y.repeat(n);
                if visual {
                    self.mode = Mode::Normal;
                    let to = sel.start;
                    return Out { edit: Some((sel, y)), to: Some(to..to), ..none };
                }
                if line {
                    let y = y.trim_end_matches('\n').to_string();
                    return if c == 'p' { let e = eol(t, cur); Out { edit: Some((e..e, format!("\n{y}"))), to: Some(e + 1..e + 1), ..none } } else { let b = bol(t, cur); Out { edit: Some((b..b, format!("{y}\n"))), to: Some(b..b), ..none } };
                }
                let p = if c == 'p' && cur < eol(t, cur) { next(t, cur) } else { cur };
                let to = p + y.len() - y.chars().next_back().map_or(0, |c| c.len_utf8());
                Out { edit: Some((p..p, y)), to: Some(to..to), ..none }
            }
            'J' => {
                let e = eol(t, cur);
                if e == t.len() {
                    return none;
                }
                let to = e + 1 + t[e + 1..].len() - t[e + 1..].trim_start_matches([' ', '\t']).len();
                Out { edit: Some((e..to, " ".into())), to: Some(e..e), ..none }
            }
            '~' => match at(t, cur) {
                Some(ch) if ch != '\n' => {
                    let s: String = if ch.is_uppercase() { ch.to_lowercase().collect() } else { ch.to_uppercase().collect() };
                    let to = cur + s.len();
                    Out { edit: Some((cur..next(t, cur), s)), to: Some(to..to), ..none }
                }
                _ => none,
            },
            'u' => Out { undo: true, ..none },
            '/' | 'n' | 'N' => Out { find: true, ..none },
            _ => none,
        }
    }

    /// Where the cursor really is: in visual mode the editor only shows the selection.
    pub fn head(&mut self, to: usize) -> usize {
        self.head.take().unwrap_or(to)
    }
    /// What to show selected for a cursor here.
    pub fn show(&self, t: &str, cur: usize) -> Range<usize> {
        if matches!(self.mode, Mode::Visual | Mode::Line) { self.selected(t, cur) } else { cur..cur }
    }

    /// The keys of the last change, to be fed back through `key`.
    pub fn repeat(&mut self) -> Vec<String> {
        self.last.clone()
    }
    pub fn replay(&mut self, on: bool) {
        self.replaying = on;
        self.now.clear();
    }

    fn selected(&self, t: &str, cur: usize) -> Range<usize> {
        let a = t.floor_char_boundary(self.anchor);
        let (a, b) = (a.min(cur), a.max(cur));
        match self.mode {
            Mode::Line => bol(t, a)..eol(t, b),
            _ => a..next(t, b),
        }
    }

    fn moved(&mut self, to: usize, _: usize) -> Out {
        Out { to: Some(to..to), ..Default::default() }
    }

    fn motion(&mut self, t: &str, cur: usize, to: usize, incl: bool, line: bool) -> Out {
        if let Some(o) = self.op.take() {
            self.opn = 0;
            let (a, b) = (cur.min(to), cur.max(to));
            return if line { self.operate(o, t, bol(t, a)..eol(t, b), true, cur) } else { self.operate(o, t, a..if incl { next(t, b) } else { b }, false, cur) };
        }
        if self.mode != Mode::Normal {
            self.head = Some(to);
        }
        Out { to: Some(to..to), ..Default::default() }
    }

    fn second(&mut self, p: char, c: char, t: &str, cur: usize) -> Out {
        let given = std::mem::take(&mut self.count).parse::<usize>().ok();
        let n = given.unwrap_or(1);
        match p {
            'g' if c == 'g' => self.motion(t, cur, given.map_or(0, |n| lines(t, 0, n as i64 - 1)), false, true),
            'f' | 't' | 'F' | 'T' => {
                self.seek = Some((p, c));
                match seek(t, cur, p, c, n) {
                    Some(to) => self.motion(t, cur, to, p.is_lowercase(), false),
                    None => {
                        self.op = None;
                        Out::default()
                    }
                }
            }
            'r' if at(t, cur).is_some_and(|x| x != '\n') => Out { edit: Some((cur..next(t, cur), c.to_string())), to: Some(cur..cur), ..Default::default() },
            'i' | 'a' => {
                let r = object(t, cur, c, p == 'a');
                match (r, self.op.take()) {
                    (Some((r, line)), Some(o)) => {
                        self.opn = 0;
                        self.operate(o, t, r, line, cur)
                    }
                    (Some((r, _)), None) => {
                        self.anchor = r.start;
                        self.head = Some(prev(t, r.end));
                        Out { to: Some(self.head.unwrap()..self.head.unwrap()), ..Default::default() }
                    }
                    _ => Out::default(),
                }
            }
            _ => {
                self.op = None;
                Out::default()
            }
        }
    }

    fn operate(&mut self, o: char, t: &str, r: Range<usize>, line: bool, cur: usize) -> Out {
        let none = Out::default();
        if o == '>' || o == '<' {
            let r = bol(t, r.start)..eol(t, r.end.max(r.start));
            let s: Vec<String> = t[r.clone()].split('\n').map(|l| if o == '>' { if l.is_empty() { String::new() } else { format!("\t{l}") } } else { l.strip_prefix('\t').or(l.strip_prefix("    ")).or(l.strip_prefix("  ")).unwrap_or(l).to_string() }).collect();
            let s = s.join("\n");
            let to = r.start;
            return Out { edit: Some((r, s)), to: Some(to..to), ..none };
        }
        self.yank = (t[r.clone()].to_string() + if line { "\n" } else { "" }, line);
        match o {
            'y' => {
                let to = if line { cur } else { r.start };
                Out { to: Some(to..to), ..none }
            }
            'c' => {
                self.mode = Mode::Insert;
                let keep = if line { lead(&t[r.clone()]) } else { String::new() };
                let to = r.start + keep.len();
                Out { edit: Some((r, keep)), to: Some(to..to), ..none }
            }
            _ => {
                // A deleted line takes its line break along, the one before it if it is last.
                let r = if !line { r } else if r.end < t.len() { r.start..r.end + 1 } else { r.start.saturating_sub(1)..r.end };
                let mut left = t.to_string();
                left.replace_range(r.clone(), "");
                let to = if line { first(&left, r.start.min(left.len())) } else if r.start > bol(&left, r.start) && r.start == eol(&left, r.start) { prev(&left, r.start) } else { r.start };
                Out { edit: Some((r, String::new())), to: Some(to..to), ..none }
            }
        }
    }
}

/// The indent and bullet a new line below this one should start with.
pub fn lead(l: &str) -> String {
    let body = l.trim_start_matches([' ', '\t']);
    let indent = &l[..l.len() - body.len()];
    let mark = if let Some(r) = body.strip_prefix("- [").and_then(|r| r.get(1..)).filter(|r| r.starts_with("] ")) {
        let _ = r;
        "- [ ] ".to_string()
    } else if let Some(m) = ["- ", "* ", "+ ", "> "].iter().find(|m| body.starts_with(**m)) {
        m.to_string()
    } else {
        match body.split_once(". ").and_then(|(n, _)| n.parse::<u32>().ok()) {
            Some(n) => format!("{}. ", n + 1),
            None => String::new(),
        }
    };
    format!("{indent}{mark}")
}

fn seek(t: &str, cur: usize, how: char, c: char, n: usize) -> Option<usize> {
    let mut i = cur;
    for x in 0..n {
        if how.is_lowercase() {
            let mut from = next(t, i);
            if how == 't' && x == 0 && at(t, from) == Some(c) {
                from = next(t, from);
            }
            i = from + t.get(from..eol(t, cur))?.find(c)?;
        } else {
            i = bol(t, cur) + t[bol(t, cur)..i].rfind(c)?;
        }
    }
    Some(match how {
        't' => prev(t, i),
        'T' => next(t, i),
        _ => i,
    })
}

fn object(t: &str, cur: usize, c: char, around: bool) -> Option<(Range<usize>, bool)> {
    match c {
        'w' => {
            let k = kind(at(t, cur)?);
            let (mut a, mut b) = (cur, cur);
            while a > bol(t, cur) && kind(at(t, prev(t, a))?) == k {
                a = prev(t, a);
            }
            while b < eol(t, cur) && at(t, b).is_some_and(|c| kind(c) == k) {
                b = next(t, b);
            }
            if around {
                while b < eol(t, cur) && at(t, b).is_some_and(|c| kind(c) == 0) {
                    b = next(t, b);
                }
            }
            Some((a..b, false))
        }
        'p' => {
            let blank = |b: usize| t[b..eol(t, b)].trim().is_empty();
            let (mut a, mut e) = (bol(t, cur), eol(t, cur));
            while a > 0 && !blank(bol(t, a - 1)) {
                a = bol(t, a - 1);
            }
            while e < t.len() && !blank(e + 1) {
                e = eol(t, e + 1);
            }
            if around && e < t.len() {
                e = eol(t, e + 1);
            }
            Some((a..e, true))
        }
        '"' | '\'' | '`' | '*' => {
            let (b, e) = (bol(t, cur), eol(t, cur));
            let marks: Vec<usize> = t[b..e].match_indices(c).map(|x| b + x.0).collect();
            let p = marks.chunks(2).find(|p| p.len() == 2 && p[1] >= cur)?;
            Some((if around { p[0]..p[1] + 1 } else { p[0] + 1..p[1] }, false))
        }
        '(' | ')' | 'b' | '[' | ']' | '{' | '}' | 'B' => {
            let (o, c) = match c {
                '(' | ')' | 'b' => ('(', ')'),
                '[' | ']' => ('[', ']'),
                _ => ('{', '}'),
            };
            let mut deep = 0;
            let a = t[..next(t, cur)].char_indices().rev().find(|(i, x)| {
                if *x == c && *i != cur {
                    deep += 1;
                } else if *x == o {
                    if deep == 0 {
                        return true;
                    }
                    deep -= 1;
                }
                false
            })?.0;
            deep = 0;
            let e = t[a + 1..].char_indices().find(|(_, x)| {
                if *x == o {
                    deep += 1;
                } else if *x == c {
                    if deep == 0 {
                        return true;
                    }
                    deep -= 1;
                }
                false
            })?.0 + a + 1;
            Some((if around { a..e + 1 } else { a + 1..e }, false))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// Feed keys, with `|` marking the cursor before and after.
    fn go(text: &str, keys: &str) -> String {
        let mut cur = text.find('|').unwrap();
        let mut t = text.replacen('|', "", 1);
        let mut v = Vim::default();
        for k in keys.split(' ') {
            let press = match k { "esc" => "escape", k => k };
            match v.key(press, &t, cur) {
                Some(o) => {
                    if let Some((r, s)) = o.edit {
                        t.replace_range(r, &s);
                    }
                    if let Some(to) = o.to {
                        cur = v.head(to.start);
                    }
                }
                None => {
                    t.insert_str(cur, press);
                    cur += press.len();
                }
            }
        }
        t.insert(cur, '|');
        t
    }

    #[test]
    fn motions_and_operators() {
        assert_eq!(go("|one two three", "w"), "one |two three");
        assert_eq!(go("|one two three", "2 w"), "one two |three");
        assert_eq!(go("|one two three", "d w"), "|two three");
        assert_eq!(go("|one two three", "2 d w"), "|three");
        assert_eq!(go("one t|wo three", "c i w x esc"), "one |x three");
        assert_eq!(go("|one two", "c w x esc"), "|x two");
        assert_eq!(go("one two|", "b"), "one |two");
        assert_eq!(go("|one two", "e"), "on|e two");
        assert_eq!(go("a\n|b\nc", "d d"), "a\n|c");
        assert_eq!(go("a\nb\n|c", "d d"), "a\n|b");
        assert_eq!(go("|a\nb\nc", "y y p"), "a\n|a\nb\nc");
        assert_eq!(go("|a\nb\nc", "d d p"), "b\n|a\nc");
        assert_eq!(go("|a\nb\nc", "d j"), "|c");
        assert_eq!(go("a b|c d", "D"), "a |b");
        assert_eq!(go("f(a, |b)", "d i ("), "f(|)");
        assert_eq!(go("say \"h|i you\" ok", "c i \" x esc"), "say \"|x\" ok");
        assert_eq!(go("|abc, def", "d t ,"), "|, def");
        assert_eq!(go("|abc, def", "f , x"), "abc| def");
        assert_eq!(go("a\nb\n|c", "g g"), "|a\nb\nc");
        assert_eq!(go("|a\nb\nc", "G"), "a\nb\n|c");
        assert_eq!(go("|héllo wörld", "w x"), "héllo |örld");
        assert_eq!(go("a|b", "~"), "aB|");
        assert_eq!(go("|a\nb", "J"), "a| b");
        assert_eq!(go("|a\nb", "> >"), "|\ta\nb");
    }

    #[test]
    fn visual_and_insert() {
        assert_eq!(go("|one two", "v e d"), "| two");
        assert_eq!(go("|a\nb\nc", "V j d"), "|c");
        assert_eq!(go("- one|", "o x esc"), "- one\n- |x");
        assert_eq!(go("- [x] one|", "o y esc"), "- [x] one\n- [ ] |y");
        assert_eq!(go("|b", "O a esc"), "|a\nb");
        assert_eq!(go("|ab", "A c esc"), "ab|c");
        assert_eq!(go("|", "x"), "|");
        assert_eq!(go("|", "d d"), "|");
        assert_eq!(go("a|", "d w"), "|a");
    }

    #[test]
    fn nothing_ever_panics() {
        // Every pair of keys from every place in awkward text.
        let t = "é (a \"b\"\n\n- [ ] ü\n\t}x";
        let keys = ["h", "j", "k", "l", "w", "b", "e", "0", "$", "^", "G", "{", "}", "d", "c", "y", "v", "V", "x", "X", "p", "P", "J", "~", "o", "O", "D", ";", ",", ">", "<", "i", "a", "g", "f", "t", "(", "\"", "p", "3", "ctrl-d", "r", "s", "S"];
        for i in t.char_indices().map(|x| x.0).chain([t.len()]) {
            for a in keys {
                for b in keys {
                    for c in ["w", "x", "d", "(", "é"] {
                        let (mut v, mut t, mut cur) = (Vim::default(), t.to_string(), i);
                        for k in [a, b, c, "escape", "p"] {
                            if let Some(o) = v.key(k, &t, cur) {
                                if let Some((r, s)) = o.edit {
                                    t.replace_range(r, &s);
                                }
                                if let Some(r) = o.to {
                                    cur = v.head(r.start);
                                    assert!(t.is_char_boundary(cur), "{a}{b}{c} at {i}: {cur} in {t:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
