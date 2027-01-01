//! Markdown for reading: tables, code and footnotes from the component library, Mermaid
//! and TeX drawn natively. Documents are untrusted, so raw HTML is text and the only
//! images shown are the ones already saved on this machine.

use crate::theme::Ink;
use gpui_kit::{prelude::FluentBuilder, component::text::{markdown_ast as mdast, MarkdownExtensions, MarkdownNode, TextView, TextViewStyle}, *};
use crate::zoom::px;
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, HashSet}, sync::{Arc, LazyLock, Mutex}};
use tdx_core::reader::{blob_dir, valid_blob};

type Drawn = Result<(Arc<Image>, f32, f32), String>;
/// Rendering a diagram takes milliseconds but runs on every reparse; keep the results.
static CACHE: LazyLock<Mutex<HashMap<[u8; 32], Drawn>>> = LazyLock::new(Default::default);

fn cached(kind: &str, src: &str, dark: bool, f: impl FnOnce() -> Result<String, String>) -> Drawn {
    let key: [u8; 32] = Sha256::digest(format!("{kind}{dark}\0{src}")).into();
    if let Some(d) = CACHE.lock().unwrap().get(&key) {
        return d.clone();
    }
    let out = f().map(|svg| {
        let (w, h) = size(&svg);
        (Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())), w, h)
    });
    CACHE.lock().unwrap().insert(key, out.clone());
    out
}

fn size(svg: &str) -> (f32, f32) {
    let head = &svg[..svg.find('>').unwrap_or(0)];
    let attr = |k: &str| head.split(&format!(" {k}=\"")).nth(1).and_then(|s| s.split('"').next()).map(String::from);
    if let Some(v) = attr("viewBox") {
        let n: Vec<f32> = v.split([' ', ',']).filter_map(|x| x.parse().ok()).collect();
        if n.len() == 4 {
            return (n[2], n[3]);
        }
    }
    let num = |k| attr(k).and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(300.);
    (num("width"), num("height"))
}

fn mermaid(src: &str) -> Drawn {
    // Diagrams are drawn on their own white card, so one rendering serves both themes.
    cached("mermaid", src, false, || {
        std::panic::catch_unwind(|| merman::Renderer::new().render_outlined_svg(src).map(|s| s.into_svg()).map_err(|e| e.to_string()))
            .unwrap_or_else(|_| Err("the renderer gave up on this diagram".into()))
    })
}

fn tex(src: &str, display: bool, dark: bool) -> Drawn {
    cached(if display { "tex" } else { "itex" }, src, dark, || {
        let nodes = ratex_parser::parse(src).map_err(|e| format!("{e:?}"))?;
        let list = ratex_layout::to_display_list(&ratex_layout::layout(&nodes, &Default::default()));
        let mut o = ratex_svg::SvgOptions::default();
        o.font_size = if display { 20. } else { 15. };
        o.padding = 1.;
        let svg = ratex_svg::render_to_svg(&list, &o);
        Ok(if dark { svg.replace("rgba(0,0,0,1)", "#ffffff").replace("#000000", "#ffffff").replace("rgb(0,0,0)", "#ffffff") } else { svg })
    })
}

struct Block {
    drawn: Drawn,
    source: String,
    card: bool,
}

fn block(n: &MarkdownNode, k: Ink) -> AnyElement {
    let Some(b) = n.data::<Block>() else { return div().into_any_element() };
    match &b.drawn {
        Ok((i, w, h)) => {
            let scale = (680. / w).min(1.);
            div()
                .my_2()
                .when(b.card, |d| d.p_3().bg(white()).border_1().border_color(k.ink))
                .child(img(i.clone()).w(px(w * scale)).h(px(h * scale)))
                .into_any_element()
        }
        // The source is still the content: show it rather than an empty box.
        Err(e) => div()
            .my_2()
            .p_2()
            .border_1()
            .border_color(k.rule)
            .font_family("Menlo")
            .text_xs()
            .child(div().text_color(k.red).child(format!("could not draw this: {}", e.lines().next().unwrap_or(""))))
            .child(b.source.clone())
            .into_any_element(),
    }
}

pub fn view(id: impl Into<ElementId>, md: &str, k: Ink) -> TextView {
    let dark = k.dark;
    let ext = MarkdownExtensions::default()
        .raw_html(false)
        .parser_revision(1 + dark as u64)
        .block_parser(move |n, _| match n {
            mdast::Node::Code(c) if c.lang.as_deref() == Some("mermaid") => {
                Some(MarkdownNode::new("figure", Block { drawn: mermaid(&c.value), source: c.value.clone(), card: true }).text(c.value.clone()).markdown(format!("```mermaid\n{}\n```", c.value)))
            }
            mdast::Node::Math(m) => Some(MarkdownNode::new("figure", Block { drawn: tex(&m.value, true, dark), source: m.value.clone(), card: false }).text(m.value.clone()).markdown(format!("$$\n{}\n$$", m.value))),
            _ => None,
        })
        .block_renderer("figure", move |n, _, _| block(n, k))
        .block_surface("lost", move |_, _| div().my_2().p_2().border_1().border_dashed().border_color(k.faint).text_color(k.soft).text_sm())
        .plugin(InlineTex { dark });
    TextView::markdown(id, md.to_string())
        .selectable(true)
        .markdown_extensions(ext)
        .style(TextViewStyle::default().paragraph_gap(rems(0.7)))
        .image_source(|src| {
            if let Some(id) = src.strip_prefix("sealed:") {
                return SEALED.lock().unwrap().get(id).cloned().map_or_else(|| "/dev/null".into(), ImageSource::Image);
            }
            // Anything not saved locally stays a dead link: opening a note must not phone home.
            ImageSource::from(local(src.as_ref()).unwrap_or_else(|| "/dev/null".into()))
        })
        .on_link_click(|url, _, window, cx| {
            if let Some(p) = url.strip_prefix("note:") {
                window.dispatch_action(crate::keys::run(format!("goto:{}", percent(p))), cx);
            } else if let Some(p) = url.strip_prefix("path:") {
                window.dispatch_action(crate::keys::run(format!("place:{}", percent(p))), cx);
            } else if url.starts_with("https://") || url.starts_with("http://") {
                cx.open_url(url);
            }
        })
}

/// Open a link from a note, a canvas or a card. Only the web, mail and Obsidian: whatever else an
/// imported file points at (a program, a disk, a server) does not run from here.
pub fn open_web(url: &str, cx: &App) {
    if ["https://", "http://", "mailto:", "obsidian://"].iter().any(|p| url.starts_with(p)) {
        cx.open_url(url);
    }
}

/// Pictures from the Vault while it is open. They have no file to point at.
static SEALED: LazyLock<Mutex<HashMap<String, Arc<Image>>>> = LazyLock::new(Default::default);

pub fn keep_sealed(ids: HashSet<String>, mut get: impl FnMut(&str) -> Option<Arc<Image>>) {
    let mut m = SEALED.lock().unwrap();
    m.retain(|k, _| ids.contains(k));
    for id in ids {
        if !m.contains_key(&id)
            && let Some(i) = get(&id)
        {
            m.insert(id, i);
        }
    }
}

pub fn drop_sealed() {
    SEALED.lock().unwrap().clear();
}

/// Where a picture named in a document is, if it is ours: a saved blob, `vault:` a path in
/// the vault, or `app:` something shipped with the app.
pub fn local(src: &str) -> Option<std::path::PathBuf> {
    if let Some(p) = src.strip_prefix("vault:") {
        let p = percent(p);
        return tdx_core::vault::Vault::open()?.at(&p).ok().filter(|_| tdx_core::vault::is_image(&p));
    }
    if let Some(p) = src.strip_prefix("docs/shots/") {
        let me = std::env::current_exe().ok()?;
        let dir = [me.parent()?.join("../Resources/shots"), concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/shots").into()].into_iter().find(|d| d.is_dir())?;
        return Some(dir.join(std::path::Path::new(p).file_name()?));
    }
    if valid_blob(src) {
        return Some(blob_dir().join(src));
    }
    // An ordinary Markdown picture: a path in the vault, never a web address.
    let p = percent(src);
    (tdx_core::vault::is_image(&p) && !p.contains(':')).then(|| tdx_core::vault::Vault::open()?.at(&p).ok()).flatten()
}

/// For a path inside a URL.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Undo %20 and friends, which Markdown needs for paths with spaces.
pub fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct InlineTex {
    dark: bool,
}

impl component::text::MarkdownPlugin for InlineTex {
    fn name(&self) -> &str {
        "itex"
    }
    fn parse(&self, node: &mdast::Node, _: &component::text::MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::InlineMath(m) = node else { return None };
        // "$5 to $10" parses as maths; prices are far more common than formulas here.
        if m.value.starts_with(char::is_whitespace) || m.value.ends_with(char::is_whitespace) || m.value.starts_with(|c: char| c.is_ascii_digit()) && m.value.contains(' ') {
            return Some(MarkdownNode::new("itex", ()).text(format!("${}$", m.value)));
        }
        Some(MarkdownNode::new("itex", Block { drawn: tex(&m.value, false, self.dark), source: m.value.clone(), card: false }).text(m.value.clone()).markdown(format!("${}$", m.value)))
    }
    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        match node.data::<Block>().map(|b| &b.drawn) {
            Some(Ok((i, w, h))) => img(i.clone()).w(px(*w)).h(px(*h)).into_any_element(),
            _ => div().child(node.as_text().to_string()).into_any_element(),
        }
    }
}
