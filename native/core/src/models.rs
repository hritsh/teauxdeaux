//! Which models an agent can use, and what they cost. Pi answers for itself; for Hermes the
//! hub reads the lists Hermes already keeps on disk, so nothing is asked of a provider.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub provider: String,
    pub id: String,
    pub name: String,
    /// How much it can hold, in tokens. 0 when unknown.
    pub window: u64,
    /// Dollars for a million tokens, in and out.
    pub cost: Option<(f64, f64)>,
    /// Paid for by a subscription, so a price would be wrong.
    pub plan: bool,
    /// How hard it can be told to think.
    pub efforts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub provider: String,
    pub model: String,
    pub effort: String,
}

/// What a conversation has used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    pub tokens: u64,
    pub window: u64,
    pub cost: f64,
}

/// An agent's model: what it uses now, what else it could, and what that has cost so far.
#[derive(Clone, Debug, Default)]
pub struct Mind {
    pub now: Choice,
    pub models: Vec<Model>,
    pub efforts: Vec<String>,
    pub used: Used,
}

impl Mind {
    pub fn model(&self) -> Option<&Model> {
        self.models.iter().find(|m| m.id == self.now.model && (self.now.provider.is_empty() || m.provider == self.now.provider))
    }

    /// Free routes may keep what is sent, so the panel says so.
    pub fn free(&self) -> bool {
        self.model().map_or_else(|| Model { id: self.now.model.clone(), ..Default::default() }.free(), Model::free)
    }
}

/// 1050000 is "1.1M", 262144 is "262k".
pub fn short(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..999_500 => format!("{}k", (n + 500) / 1000),
        _ => format!("{:.1}M", n as f64 / 1e6).replace(".0M", "M"),
    }
}

/// Small sums keep enough digits to say something.
pub fn money(d: f64) -> String {
    if d == 0. {
        "$0".into()
    } else if d < 0.01 {
        format!("${d:.4}")
    } else {
        format!("${d:.2}")
    }
}

impl Model {
    pub fn price(&self) -> String {
        match self.cost {
            _ if self.plan => "on your plan".into(),
            Some((i, o)) if i == 0. && o == 0. => "free".into(),
            Some((i, o)) => format!("{} in, {} out", money(i), money(o)),
            None => String::new(),
        }
    }

    /// Free routes may keep what is sent.
    pub fn free(&self) -> bool {
        !self.plan && (self.id.contains(":free") || self.id.ends_with("/free") || self.cost == Some((0., 0.)))
    }

    /// The dollars a request cost, 0 when it is covered or unknown.
    pub fn spent(&self, input: u64, output: u64) -> f64 {
        if self.plan { 0. } else { self.cost.map_or(0., |(i, o)| (input as f64 * i + output as f64 * o) / 1e6) }
    }

    pub fn from_pi(v: &Value) -> Option<Self> {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let price = |k: &str| v["cost"][k].as_f64();
        Some(Self { provider: s("provider"), id: v["id"].as_str()?.into(), name: s("name"), window: v["contextWindow"].as_u64().unwrap_or(0), cost: price("input").zip(price("output")), plan: false, efforts: vec![] })
    }
}

/// What Hermes uses now, and what it could use: only providers it is signed in to.
pub fn hermes(dir: &Path) -> Result<(Choice, Vec<Model>)> {
    let json = |n: &str| -> Value { std::fs::read(dir.join(n)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() };
    let c: serde_yaml_ng::Value = serde_yaml_ng::from_str(&std::fs::read_to_string(dir.join("config.yaml")).context("Hermes is not set up on the hub")?)?;
    let s = |v: &serde_yaml_ng::Value| v.as_str().unwrap_or("").to_string();
    let now = Choice { provider: s(&c["model"]["provider"]), model: s(&c["model"]["default"]), effort: s(&c["agent"]["reasoning_effort"]) };
    let (lists, about, keys) = (json("provider_models_cache.json"), json("models_dev_cache.json"), json("auth.json"));
    let mut v = vec![];
    for (p, l) in lists.as_object().into_iter().flatten().filter(|(p, _)| keys["credential_pool"][p.as_str()].as_array().is_some_and(|a| !a.is_empty())) {
        let plan = p == "openai-codex";
        let known = &about[if plan { "openai" } else { p }]["models"];
        for id in l["models"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
            let m = &known[id];
            let efforts = m["reasoning_options"].as_array().into_iter().flatten().filter(|o| o["type"] == "effort").flat_map(|o| o["values"].as_array().into_iter().flatten()).filter_map(|x| x.as_str().map(String::from)).collect();
            v.push(Model { provider: p.clone(), id: id.into(), name: m["name"].as_str().unwrap_or("").into(), window: m["limit"]["context"].as_u64().unwrap_or(0), cost: m["cost"]["input"].as_f64().zip(m["cost"]["output"].as_f64()), plan, efforts });
        }
    }
    Ok((now, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_signed_in_providers_are_offered() {
        let d = std::env::temp_dir().join(format!("models-{}", crate::store::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let w = |n: &str, t: &str| std::fs::write(d.join(n), t).unwrap();
        w("config.yaml", "model:\n  default: luna\n  provider: openai-codex\nagent:\n  reasoning_effort: low\n");
        w("auth.json", r#"{"credential_pool":{"openai-codex":[{"k":1}],"nous":[]}}"#);
        w("provider_models_cache.json", r#"{"openai-codex":{"models":["luna","odd"]},"anthropic":{"models":["x"]}}"#);
        w("models_dev_cache.json", r#"{"openai":{"models":{"luna":{"name":"Luna","limit":{"context":1050000},"cost":{"input":1,"output":2},"reasoning_options":[{"type":"effort","values":["low","high"]}]}}}}"#);
        let (now, v) = hermes(&d).unwrap();
        assert_eq!((now.model.as_str(), now.effort.as_str(), v.len()), ("luna", "low", 2));
        assert_eq!((v[0].price().as_str(), v[0].efforts.len(), v[0].spent(1000, 1000)), ("on your plan", 2, 0.));
        assert_eq!((v[1].window, v[1].price().as_str()), (0, "on your plan"));
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!([short(950), short(262_144), short(999_800), short(1_050_000)], ["950", "262k", "1M", "1.1M"].map(String::from));
        let paid = Model { cost: Some((0.2, 1.)), ..Default::default() };
        assert!((paid.spent(10_000, 1000) - 0.003).abs() < 1e-9);
        assert_eq!(money(0.003), "$0.0030");
    }
}
