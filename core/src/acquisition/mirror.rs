//! Mirror order and per-device health.
//!
//! The compiled five-host list in [`BOOTSTRAP_MIRRORS`] is the cold-start
//! truth. Live domains discovered from SLUM are additive candidates (see
//! `discovery.rs`); every real request still updates local health here.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The compiled bootstrap order. `.la` and `.gl` are Cloudflare-protected and
/// therefore last, never first.
pub const BOOTSTRAP_MIRRORS: [&str; 5] = [
    "https://libgen.li",
    "https://libgen.bz",
    "https://libgen.vg",
    "https://libgen.la",
    "https://libgen.gl",
];

const INITIAL_COOLDOWN: Duration = Duration::from_secs(15);
const MAX_COOLDOWN: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
pub struct Mirror {
    pub base: String,
    pub host: String,
}

impl Mirror {
    pub fn new(base: impl Into<String>) -> Self {
        let base = base.into().trim_end_matches('/').to_owned();
        let host = base
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(&base)
            .split('/')
            .next()
            .unwrap_or(&base)
            .to_owned();
        Self { base, host }
    }
}

/// A live health view for diagnostics and tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorHealth {
    pub host: String,
    pub failures: u32,
    pub cooling_down: bool,
    pub last_success: bool,
}

#[derive(Debug, Clone, Default)]
struct HealthEntry {
    failures: u32,
    cooldown_until: Option<Instant>,
    last_success: Option<Instant>,
}

/// Per-device success/failure memory. Two consecutive transient failures put a
/// host into exponential cooldown; any success resets it.
#[derive(Debug, Default)]
pub struct HealthRegistry {
    entries: HashMap<String, HealthEntry>,
}

impl HealthRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(&mut self, host: &str) -> &mut HealthEntry {
        self.entries.entry(host.to_owned()).or_default()
    }

    pub fn record_failure(&mut self, host: &str) {
        let entry = self.entry(host);
        entry.failures = entry.failures.saturating_add(1);
        if entry.failures >= 2 {
            let exponent = (entry.failures - 2).min(5);
            let base = INITIAL_COOLDOWN
                .checked_mul(1u32 << exponent)
                .unwrap_or(MAX_COOLDOWN)
                .min(MAX_COOLDOWN);
            // Deterministic per-host jitter keeps retries from synchronising
            // without needing a random-number dependency.
            let jitter = (host.bytes().map(u32::from).sum::<u32>() % 20) as f64 / 100.0;
            entry.cooldown_until = Some(Instant::now() + base.mul_f64(1.0 + jitter));
        }
    }

    pub fn record_success(&mut self, host: &str) {
        let entry = self.entry(host);
        entry.failures = 0;
        entry.cooldown_until = None;
        entry.last_success = Some(Instant::now());
    }

    /// 0 = trial (a cooled host whose timer has expired), 1 = healthy,
    /// 2 = cooling down.
    fn rank(&self, host: &str, now: Instant) -> u8 {
        let Some(entry) = self.entries.get(host) else {
            return 1;
        };
        match entry.cooldown_until {
            Some(until) if until > now => 2,
            Some(_) => 0,
            None => 1,
        }
    }

    pub fn snapshot(&self, mirrors: &[Mirror]) -> Vec<MirrorHealth> {
        let now = Instant::now();
        mirrors
            .iter()
            .map(|mirror| {
                let entry = self.entries.get(&mirror.host).cloned().unwrap_or_default();
                MirrorHealth {
                    host: mirror.host.clone(),
                    failures: entry.failures,
                    cooling_down: entry.cooldown_until.is_some_and(|until| until > now),
                    last_success: entry.last_success.is_some(),
                }
            })
            .collect()
    }
}

/// Order mirrors by local health first, then the SLUM tier hint, then the
/// order they arrived in (compiled bootstrap, then discovered). A fresh local
/// success always outranks a stale snapshot.
pub fn order_mirrors(
    mirrors: &[Mirror],
    registry: &HealthRegistry,
    ranks: &HashMap<String, u8>,
) -> Vec<Mirror> {
    let now = Instant::now();
    let mut ranked: Vec<(u8, u8, usize, Mirror)> = mirrors
        .iter()
        .enumerate()
        .map(|(index, mirror)| {
            let health = registry.rank(&mirror.host, now);
            let hint = ranks.get(&mirror.host).copied().unwrap_or(1);
            (health, hint, index, mirror.clone())
        })
        .collect();
    ranked.sort_by_key(|(health, hint, index, _)| (*health, *hint, *index));
    ranked.into_iter().map(|(_, _, _, mirror)| mirror).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_failures_cool_a_host_and_success_resets_it() {
        let mut registry = HealthRegistry::new();
        registry.record_failure("libgen.li");
        assert!(!registry.snapshot(&[Mirror::new("https://libgen.li")])[0].cooling_down);
        registry.record_failure("libgen.li");
        assert!(registry.snapshot(&[Mirror::new("https://libgen.li")])[0].cooling_down);
        registry.record_success("libgen.li");
        let snapshot = registry.snapshot(&[Mirror::new("https://libgen.li")]);
        assert!(!snapshot[0].cooling_down);
        assert_eq!(snapshot[0].failures, 0);
    }

    #[test]
    fn slum_tiers_reorder_but_never_drop_a_bootstrap_mirror() {
        let mirrors = vec![
            Mirror::new("https://libgen.li"),
            Mirror::new("https://libgen.bz"),
            Mirror::new("https://libgen.gl"),
        ];
        let ranks = HashMap::from([
            ("libgen.bz".to_owned(), 0),
            ("libgen.gl".to_owned(), 1),
            ("libgen.li".to_owned(), 3),
        ]);
        let ordered = order_mirrors(&mirrors, &HealthRegistry::new(), &ranks);
        assert_eq!(
            ordered
                .iter()
                .map(|mirror| mirror.host.as_str())
                .collect::<Vec<_>>(),
            vec!["libgen.bz", "libgen.gl", "libgen.li"]
        );
    }
}
