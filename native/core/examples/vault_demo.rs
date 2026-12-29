//! Fill a scratch database's Vault with made-up posts, for screenshots and trying things.
//! TDX_DIR=/somewhere/scratch cargo run -p tdx-core --example vault_demo
use tdx_core::{safe::{Entry, Safe}, store::Store};

fn main() -> anyhow::Result<()> {
    anyhow::ensure!(std::env::var_os("TDX_DIR").is_some(), "set TDX_DIR to a scratch folder");
    let mut s = Store::open_default()?;
    let v = Safe::create(&mut s, "made up password").or_else(|_| Safe::with_password(&s, "made up password"))?;
    let img = image::RgbaImage::from_fn(900, 420, |x, y| {
        let sun = (x as f32 - 640.).hypot(y as f32 - 150.) < 60.;
        if sun { image::Rgba([255, 221, 120, 255]) } else if y > 270 { image::Rgba([30, 50 + (y / 8) as u8, 90, 255]) } else { image::Rgba([90 + (y / 3) as u8, 70, 140, 255]) }
    });
    let mut png = std::io::Cursor::new(vec![]);
    img.write_to(&mut png, image::ImageFormat::Png)?;
    let pic = v.put_pic(&mut s, png.get_ref())?;
    let posts = [
        ("2026-12-27", "Blue hour", format!("# Blue hour\n\nWalked home the long way tonight. The lake was completely flat and I counted eleven boats.\n\n![the lake](sealed:{pic})\n\n- cold hands\n- good coffee"), vec!["winter", "walks"]),
        ("2026-12-12", "On keeping a list", "> **moth**\n>\n> a list is a small promise\n\nI keep breaking mine, but they get shorter.".into(), vec![]),
        ("2026-11-30", "First snow", "First snow. The bus driver said good morning to everyone, twice.".into(), vec!["winter"]),
        ("2025-12-29", "The kite", "Made a kite out of a rain jacket. It flew for nine seconds and then it was a rain jacket again.".into(), vec!["projects"]),
        ("2025-06-03", "Tomatoes", "The tomatoes have opinions this year.".into(), vec![]),
        ("2024-03-19", "Bread, again", "Bread, again. This one could stop a door.".into(), vec!["projects"]),
    ];
    let ms = |d: &str| d.parse::<chrono::NaiveDate>().unwrap().and_hms_opt(17, 0, 0).unwrap().and_utc().timestamp_millis();
    for (n, (d, t, b, tags)) in posts.into_iter().enumerate() {
        v.put(&mut s, &Entry { id: format!("post-{n}"), kind: "post".into(), title: t.into(), day: d.into(), body: b, tags: tags.into_iter().map(String::from).collect(), url: "https://example.com".into(), from: "Tumblr".into(), at: ms(d), changed: ms(d), old: if n == 1 { vec![(ms("2026-12-20"), "I keep breaking mine.".into())] } else { vec![] }, ..Default::default() })?;
    }
    v.put(&mut s, &Entry { id: "add-1".into(), kind: "add".into(), about: "post-0".into(), from: "me".into(), body: "What I left out: I nearly called, and then walked another lap instead.".into(), at: ms("2026-12-28"), ..Default::default() })?;
    v.put(&mut s, &Entry { id: "n1".into(), kind: "note".into(), title: "Things to ask in March".into(), body: "- [ ] the lamp\n- [x] the lease\n\nNobody else needs this one.".into(), at: ms("2026-12-20"), changed: ms("2026-12-20"), ..Default::default() })?;
    // Stops the app asking a real blog during a demo.
    v.put(&mut s, &Entry { id: "tumblr-state".into(), kind: "state".into(), body: serde_json::json!({"whole": true, "seen": [], "at": tdx_core::store::now_ms()}).to_string(), ..Default::default() })?;
    Ok(())
}
