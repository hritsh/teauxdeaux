//! `.canvas` files: Obsidian's open format, read and written without losing anything this
//! app does not know about.

use serde_json::{Map, Value, json};

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    /// text, file, link or group
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The text, file path, address or group label.
    pub text: String,
    /// "1" to "6", or "#rrggbb".
    pub color: Option<String>,
    raw: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub sides: (Option<String>, Option<String>),
    pub label: String,
    pub color: Option<String>,
    raw: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Doc {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    raw: Map<String, Value>,
}

fn field(kind: &str) -> &'static str {
    match kind {
        "file" => "file",
        "link" => "url",
        "group" => "label",
        _ => "text",
    }
}

impl Node {
    pub fn new(kind: &str, text: &str, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { id: crate::store::new_id().replace('-', "").chars().take(16).collect(), kind: kind.into(), x, y, w, h, text: text.into(), color: None, raw: Map::new() }
    }
    /// Another one like it, a little down and right.
    pub fn twin(&self) -> Self {
        Self { id: Self::new("", "", 0., 0., 0., 0.).id, x: self.x + 30., y: self.y + 30., ..self.clone() }
    }
    pub fn mid(&self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }
    pub fn side(&self, s: &str) -> (f32, f32) {
        let (x, y) = self.mid();
        match s {
            "left" => (self.x, y),
            "right" => (self.x + self.w, y),
            "top" => (x, self.y),
            _ => (x, self.y + self.h),
        }
    }
    pub fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// The sides of two boxes that face each other.
pub fn facing(a: &Node, b: &Node) -> (&'static str, &'static str) {
    let (p, q) = (a.mid(), b.mid());
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    if dx.abs() * (a.h + b.h) > dy.abs() * (a.w + b.w) {
        if dx > 0. { ("right", "left") } else { ("left", "right") }
    } else if dy > 0. {
        ("bottom", "top")
    } else {
        ("top", "bottom")
    }
}

impl Doc {
    pub fn parse(t: &str) -> Result<Self, String> {
        if t.trim().is_empty() {
            return Ok(Self::default());
        }
        let Value::Object(mut raw) = serde_json::from_str(t).map_err(|e| e.to_string())? else { return Err("not a canvas".into()) };
        let take = |raw: &mut Map<String, Value>, k: &str| raw.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let s = |m: &Map<String, Value>, k: &str| m.get(k).and_then(|v| v.as_str()).map(String::from);
        let nodes = take(&mut raw, "nodes")
            .into_iter()
            .filter_map(|n| {
                let Value::Object(m) = n else { return None };
                let f = |k: &str, d: f64| m.get(k).and_then(|v| v.as_f64()).unwrap_or(d) as f32;
                let kind = s(&m, "type").unwrap_or("text".into());
                Some(Node { id: s(&m, "id")?, x: f("x", 0.), y: f("y", 0.), w: f("width", 250.).max(10.), h: f("height", 60.).max(10.), text: s(&m, field(&kind)).unwrap_or_default(), color: s(&m, "color"), kind, raw: m })
            })
            .collect();
        let edges = take(&mut raw, "edges")
            .into_iter()
            .filter_map(|e| {
                let Value::Object(m) = e else { return None };
                Some(Edge { id: s(&m, "id")?, from: s(&m, "fromNode")?, to: s(&m, "toNode")?, sides: (s(&m, "fromSide"), s(&m, "toSide")), label: s(&m, "label").unwrap_or_default(), color: s(&m, "color"), raw: m })
            })
            .collect();
        for k in ["nodes", "edges"] {
            raw.entry(k).or_insert(json!([]));
        }
        Ok(Self { nodes, edges, raw })
    }

    /// Laid out the way Obsidian writes it, one box a line, so versions compare well.
    pub fn text(&self) -> String {
        let line = |mut m: Map<String, Value>, set: Vec<(&str, Value)>| {
            for (k, v) in set {
                if v.is_null() || (k == "label" && v == "") {
                    m.shift_remove(k);
                } else {
                    m.insert(k.into(), v);
                }
            }
            Value::Object(m).to_string()
        };
        let n: Vec<String> = self.nodes.iter().map(|n| line(n.raw.clone(), vec![("id", json!(n.id)), ("type", json!(n.kind)), (field(&n.kind), json!(n.text)), ("x", json!(n.x.round() as i64)), ("y", json!(n.y.round() as i64)), ("width", json!(n.w.round() as i64)), ("height", json!(n.h.round() as i64)), ("color", json!(n.color))])).collect();
        let e: Vec<String> = self.edges.iter().map(|e| line(e.raw.clone(), vec![("id", json!(e.id)), ("fromNode", json!(e.from)), ("fromSide", json!(e.sides.0)), ("toNode", json!(e.to)), ("toSide", json!(e.sides.1)), ("label", json!(e.label)), ("color", json!(e.color))])).collect();
        let list = |v: Vec<String>| if v.is_empty() { "[]".to_string() } else { format!("[\n\t\t{}\n\t]", v.join(",\n\t\t")) };
        let mut keys: Vec<String> = vec![];
        let (mut n, mut e) = (Some(list(n)), Some(list(e)));
        for (k, v) in &self.raw {
            let v = match k.as_str() {
                "nodes" => n.take().unwrap_or_default(),
                "edges" => e.take().unwrap_or_default(),
                _ => v.to_string(),
            };
            keys.push(format!("\t{}:{v}", json!(k)));
        }
        keys.extend(n.map(|n| format!("\t\"nodes\":{n}")));
        keys.extend(e.map(|e| format!("\t\"edges\":{e}")));
        format!("{{\n{}\n}}", keys.join(",\n"))
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn join(&mut self, a: &str, b: &str) {
        let (Some(x), Some(y)) = (self.node(a), self.node(b)) else { return };
        if a == b || self.edges.iter().any(|e| e.from == a && e.to == b) {
            return;
        }
        let (s, t) = facing(x, y);
        let id = Node::new("", "", 0., 0., 0., 0.).id;
        self.edges.push(Edge { id, from: a.into(), to: b.into(), sides: (Some(s.into()), Some(t.into())), label: String::new(), color: None, raw: Map::new() });
    }

    /// Lines go with the boxes they touch.
    pub fn remove(&mut self, id: &str) {
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.id != id && e.from != id && e.to != id);
    }

    /// Everything's box: left, top, right, bottom.
    pub fn extent(&self) -> Option<(f32, f32, f32, f32)> {
        self.nodes.iter().map(|n| (n.x, n.y, n.x + n.w, n.y + n.h)).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }
}

/// A pen stroke as an SVG and its box, smoothed through the middles of its points.
pub fn stroke(p: &[(f32, f32)], colour: &str, width: f32) -> Option<(String, (f32, f32, f32, f32))> {
    let first = *p.first()?;
    let pad = width * 1.5;
    let b = p.iter().fold((first.0, first.1, first.0, first.1), |b, q| (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1)));
    let (x, y, w, h) = (b.0 - pad, b.1 - pad, b.2 - b.0 + pad * 2., b.3 - b.1 + pad * 2.);
    let at = |q: (f32, f32)| format!("{:.1} {:.1}", q.0 - x, q.1 - y);
    let mut d = format!("M{}", at(first));
    if p.len() == 1 {
        d += &format!("L{}", at((first.0 + 0.1, first.1)));
    }
    for q in p.windows(2) {
        d += &format!("Q{} {}", at(q[0]), at(((q[0].0 + q[1].0) / 2., (q[0].1 + q[1].1) / 2.)));
    }
    if p.len() > 1 {
        d += &format!("L{}", at(*p.last()?));
    }
    Some((format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"0 0 {w:.1} {h:.1}\"><path d=\"{d}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"{width}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>"), (x, y, w, h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_unknown_is_lost() {
        let t = "{\n\t\"nodes\":[\n\t\t{\"id\":\"a\",\"type\":\"text\",\"text\":\"hi \\\"you\\\"\",\"x\":-10,\"y\":5,\"width\":250,\"height\":60,\"odd\":[1]},\n\t\t{\"id\":\"b\",\"type\":\"file\",\"file\":\"x/y.md\",\"x\":400,\"y\":0,\"width\":400,\"height\":400,\"subpath\":\"#h\"}\n\t],\n\t\"edges\":[\n\t\t{\"id\":\"e\",\"fromNode\":\"a\",\"fromSide\":\"right\",\"toNode\":\"b\",\"toSide\":\"left\"}\n\t],\n\t\"metadata\":{\"v\":1}\n}";
        let mut d = Doc::parse(t).unwrap();
        assert_eq!(d.text(), t, "read and write is the same file");
        d.nodes[0].x = 3.4;
        d.nodes[0].color = Some("4".into());
        let u = d.text();
        assert!(u.contains("\"x\":3,") && u.contains("\"odd\":[1]") && u.contains("\"color\":\"4\"") && u.contains("subpath"));
        assert_eq!(Doc::parse(&u).unwrap().text(), u);
        d.join("b", "a");
        assert_eq!((d.edges.len(), d.edges[1].sides.0.as_deref()), (2, Some("left")));
        d.remove("a");
        assert_eq!((d.nodes.len(), d.edges.len()), (1, 0));
        assert_eq!(Doc::parse("").unwrap().text(), "{\n\t\"nodes\":[],\n\t\"edges\":[]\n}");
        assert!(Doc::parse("[1]").is_err() && Doc::parse("{").is_err());
    }

    #[test]
    fn strokes_fit_their_box() {
        let (s, b) = stroke(&[(10., 10.), (20., 30.), (50., 20.)], "#000", 4.).unwrap();
        assert_eq!(b, (4., 4., 52., 32.));
        assert!(s.contains("M6.0 6.0Q"));
        assert!(stroke(&[], "#000", 4.).is_none() && stroke(&[(1., 1.)], "#000", 4.).is_some());
    }
}
