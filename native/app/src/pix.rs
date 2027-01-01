//! Pixel icons, drawn from the grids in `art/icons.txt`. One texture per icon and size,
//! made once, always a whole number of device pixels per cell so they stay sharp.

use crate::theme::Ink;
use gpui_kit::*;
use crate::zoom::{px, real};
use std::{collections::HashMap, sync::{Arc, LazyLock, Mutex}};

const ART: &str = include_str!("../../art/icons.txt");

static GRIDS: LazyLock<HashMap<&'static str, Vec<&'static str>>> = LazyLock::new(|| {
    let mut m: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut at = "";
    for l in ART.lines() {
        if let Some(n) = l.strip_prefix("@ ") {
            at = n.trim();
        } else if l.len() == 16 && !at.is_empty() {
            m.entry(at).or_default().push(l);
        }
    }
    m
});

fn colour(c: u8) -> [u8; 4] {
    let rgb: u32 = match c {
        b'K' => 0x000000,
        b'W' => 0xffffff,
        b'L' => 0xc0c0c0,
        b'D' => 0x555555,
        b'R' => 0xff3b30,
        b'O' => 0xff8c1a,
        b'Y' => 0xffdd33,
        b'G' => 0x55dd33,
        b'C' => 0x66ddff,
        b'B' => 0x3399ff,
        b'N' => 0x0b3d91,
        b'P' => 0x8a4bff,
        b'M' => 0xff7ac0,
        b'T' => 0xa65c2e,
        b'S' => 0xffcfa0,
        _ => return [0; 4],
    };
    [rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, 255]
}

static CACHE: LazyLock<Mutex<HashMap<(String, u32), Arc<RenderImage>>>> = LazyLock::new(Default::default);

fn texture(name: &str, cells: u32) -> Option<Arc<RenderImage>> {
    let grid = GRIDS.get(name)?;
    let key = (name.to_string(), cells);
    if let Some(i) = CACHE.lock().unwrap().get(&key) {
        return Some(i.clone());
    }
    let n = 16 * cells;
    let i = image::RgbaImage::from_fn(n, n, |x, y| image::Rgba(colour(grid.get((y / cells) as usize).map_or(b'.', |r| r.as_bytes()[(x / cells) as usize]))));
    let i = Arc::new(RenderImage::new(vec![image::Frame::new(i)]));
    CACHE.lock().unwrap().insert(key, i.clone());
    Some(i)
}

pub fn has(name: &str) -> bool {
    GRIDS.contains_key(name)
}

pub fn names() -> Vec<&'static str> {
    let mut v: Vec<_> = GRIDS.keys().copied().collect();
    v.sort();
    v
}

/// An icon `size` points wide. 8, 16, 24, 32… are exact on a Retina screen.
pub fn pix(name: &str, size: f32) -> AnyElement {
    match texture(if has(name) { name } else { "box" }, ((size * 2. / 16.).round() as u32).max(1)) {
        Some(i) => img(ImageSource::Render(i)).size(px(size)).flex_none().into_any_element(),
        None => div().size(px(size)).into_any_element(),
    }
}

/// An icon on a square of its category's colour.
pub fn tile(name: &str, colour: Option<&str>, size: f32, k: Ink) -> Div {
    let bg = colour.map_or(k.hover, |c| k.solid(c).0);
    let inner = if size >= 40. { 32. } else { 16. };
    div().size(px(size)).flex_none().flex().items_center().justify_center().bg(bg).child(pix(name, inner))
}

/// The same at any size. Past what is kept as a texture it is painted cell by cell, so a huge
/// icon is as sharp as a small one and costs no memory.
pub fn tile_at(name: &str, colour: Option<&str>, size: f32, k: Ink) -> Div {
    if (size - 20.).abs() < 0.5 {
        return tile(name, colour, 20., k);
    }
    let grid = GRIDS.get(name).or_else(|| GRIDS.get("box"));
    let bg = colour.map_or(k.hover, |c| k.solid(c).0);
    div().size(px(size)).flex_none().bg(bg).child(
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let Some(grid) = grid else { return };
                let c = f32::from(b.size.width) * 0.8 / 16.;
                let o = b.origin + point(real(c * 2.), real(c * 2.));
                for (y, row) in grid.iter().enumerate() {
                    let row = row.as_bytes();
                    let mut x = 0;
                    while x < row.len() {
                        let n = row[x..].iter().take_while(|v| **v == row[x]).count();
                        let [b, g, r, a] = self::colour(row[x]);
                        if a > 0 {
                            // A hair over, so no seams show between cells.
                            let at = Bounds::new(o + point(real(x as f32 * c), real(y as f32 * c)), gpui_kit::size(real(n as f32 * c + 0.3), real(c + 0.3)));
                            window.paint_quad(fill(at, rgb((r as u32) << 16 | (g as u32) << 8 | b as u32)));
                        }
                        x += n;
                    }
                }
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_category_has_its_icon() {
        for c in tdx_core::model::CATS {
            assert!(super::has(c.3), "{}", c.3);
        }
        assert!(super::GRIDS.values().all(|g| g.len() == 16));
        assert!(super::names().len() > 70);
    }
}
