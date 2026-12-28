//! Fractional index keys, compatible with the `fractional-indexing` npm package v1 used,
//! so imported boards keep their exact order. A drop writes one row and never reindexes.

const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn idx(c: u8) -> usize {
    DIGITS.iter().position(|d| *d == c).unwrap_or(0)
}

fn int_len(head: u8) -> Option<usize> {
    match head {
        b'a'..=b'z' => Some((head - b'a') as usize + 2),
        b'A'..=b'Z' => Some((b'Z' - head) as usize + 2),
        _ => None,
    }
}

fn split(key: &str) -> Option<(&str, &str)> {
    let n = int_len(*key.as_bytes().first()?)?;
    (key.is_ascii() && key.len() >= n).then(|| key.split_at(n))
}

/// A string strictly between `a` and `b` (fraction digits only; `b` None = unbounded).
fn midpoint(a: &str, b: Option<&str>) -> String {
    if let Some(b) = b {
        let (ab, bb) = (a.as_bytes(), b.as_bytes());
        let mut n = 0;
        while n < bb.len() && *ab.get(n).unwrap_or(&b'0') == bb[n] {
            n += 1;
        }
        if n > 0 {
            return format!("{}{}", &b[..n], midpoint(a.get(n..).unwrap_or(""), Some(&b[n..])));
        }
    }
    let da = a.bytes().next().map(idx).unwrap_or(0);
    let db = b.and_then(|b| b.bytes().next()).map(idx).unwrap_or(DIGITS.len());
    if db > da + 1 {
        return (DIGITS[(da + db).div_ceil(2)] as char).to_string();
    }
    match b {
        Some(b) if b.len() > 1 => b[..1].to_string(),
        _ => format!("{}{}", DIGITS[da] as char, midpoint(a.get(1..).unwrap_or(""), None)),
    }
}

fn step(int: &str, up: bool) -> Option<String> {
    let mut b = int.as_bytes().to_vec();
    for i in (1..b.len()).rev() {
        let d = idx(b[i]);
        if up && d + 1 < DIGITS.len() {
            b[i] = DIGITS[d + 1];
            return String::from_utf8(b).ok();
        }
        if !up && d > 0 {
            b[i] = DIGITS[d - 1];
            return String::from_utf8(b).ok();
        }
        b[i] = if up { b'0' } else { b'z' };
    }
    // The whole run carried: the head changes and the integer part grows or shrinks.
    let head = match (b[0], up) {
        (b'Z', true) => return Some("a0".into()),
        (b'a', false) => return Some("Zz".into()),
        (b'z', true) | (b'A', false) => return None,
        (h, true) => h + 1,
        (h, false) => h - 1,
    };
    let mut out = vec![head];
    out.resize(int_len(head)?, if up { b'0' } else { b'z' });
    String::from_utf8(out).ok()
}

/// A key between two neighbours. Out-of-order or malformed neighbours (possible after a
/// merge of two offline edits) degrade to "just after `a`" instead of failing the drop.
pub fn between(a: Option<&str>, b: Option<&str>) -> String {
    let a = a.filter(|k| split(k).is_some());
    let mut b = b.filter(|k| split(k).is_some());
    if let (Some(x), Some(y)) = (a, b)
        && x >= y
    {
        b = None;
    }
    match (a.and_then(split), b.and_then(split)) {
        (None, None) => "a0".into(),
        (None, Some((ib, fb))) => {
            if !fb.is_empty() {
                return ib.into();
            }
            step(ib, false).unwrap_or_else(|| format!("{ib}{}", midpoint("", Some(fb))))
        }
        (Some((ia, fa)), None) => step(ia, true).unwrap_or_else(|| format!("{ia}{}", midpoint(fa, None))),
        (Some((ia, fa)), Some((ib, fb))) => {
            if ia == ib {
                return format!("{ia}{}", midpoint(fa, Some(fb)));
            }
            match step(ia, true) {
                Some(i) if Some(i.as_str()) < b => i,
                _ => format!("{ia}{}", midpoint(fa, None)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::between;

    #[test]
    fn known_values_match_the_npm_package() {
        assert_eq!(between(None, None), "a0");
        assert_eq!(between(Some("a0"), None), "a1");
        assert_eq!(between(None, Some("a0")), "Zz");
        assert_eq!(between(Some("a0"), Some("a1")), "a0V");
        assert_eq!(between(Some("a0V"), Some("a1")), "a0l");
        assert_eq!(between(Some("Zz"), Some("a0")), "ZzV");
        assert_eq!(between(Some("az"), None), "b00");
    }

    #[test]
    fn same_gap_never_exhausts() {
        for side in [true, false] {
            let (mut lo, mut hi) = ("a0".to_string(), "a1".to_string());
            for _ in 0..500 {
                let k = between(Some(&lo), Some(&hi));
                assert!(lo < k && k < hi, "{lo} < {k} < {hi}");
                if side { lo = k } else { hi = k }
            }
        }
    }

    #[test]
    fn prepending_and_appending_stay_ordered() {
        let mut k = between(None, None);
        for _ in 0..500 {
            let n = between(None, Some(&k));
            assert!(n < k);
            k = n;
        }
        for _ in 0..1000 {
            let n = between(Some(&k), None);
            assert!(n > k);
            k = n;
        }
    }

    #[test]
    fn backwards_neighbours_do_not_panic() {
        assert!(between(Some("a5"), Some("a1")).as_str() > "a5");
    }
}
