//! The libinput plugin that multiplies movement beyond KDE's 2x limit.
//!
//! KDE loads libinput plugins only at login. The plugin file records when each
//! mouse was unlocked, so the app can tell whether the multiplier is live yet.

use std::{collections::BTreeMap, fs, path::Path, time::SystemTime};

pub const FACTOR: u32 = 4;
const PLUGIN: &str = "/etc/libinput/plugins/10-mouse-speed.lua";

/// Mouse id to the Unix time it was unlocked.
type Mice = BTreeMap<String, u64>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Boost {
    Locked,
    /// Unlocked, but KDE has not loaded it yet.
    NextLogin,
    Live,
}

impl Boost {
    /// The multiplier in effect right now.
    pub fn factor(self) -> f64 {
        if self == Boost::Live { f64::from(FACTOR) } else { 1.0 }
    }
}

pub fn key(vendor: u32, product: u32) -> String {
    format!("{vendor:04x}:{product:04x}")
}

fn valid_key(key: &str) -> bool {
    key.len() == 9
        && key.bytes().enumerate().all(|(i, b)| match i {
            4 => b == b':',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

fn parse(text: &str) -> Mice {
    text.lines()
        .filter_map(|line| {
            let (key, since) = line.trim().strip_prefix("[\"")?.split_once("\"] = ")?;
            let since = since.trim_end_matches(',').parse().ok()?;
            valid_key(key).then(|| (key.to_owned(), since))
        })
        .collect()
}

fn render(mice: &Mice) -> String {
    let lines: String = mice.iter().map(|(k, since)| format!("    [\"{k}\"] = {since},\n")).collect();
    include_str!("plugin.lua")
        .replace("    -- MICE\n", &lines)
        .replace("FACTOR", &FACTOR.to_string())
}

fn load() -> Mice {
    fs::read_to_string(PLUGIN).map(|t| parse(&t)).unwrap_or_default()
}

fn state_in(mice: &Mice, key: &str, kwin_start: u64) -> Boost {
    match mice.get(key) {
        Some(&since) if kwin_start > since => Boost::Live,
        Some(_) => Boost::NextLogin,
        None => Boost::Locked,
    }
}

pub fn state(key: &str, kwin_start: u64) -> Boost {
    state_in(&load(), key, kwin_start)
}

/// Runs as root through pkexec: `mouse-speed --unlock <vendor:product>`.
pub fn unlock(key: &str) -> Result<(), String> {
    if !valid_key(key) {
        return Err("invalid mouse id".into());
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|e| e.to_string())?;
    let mut mice = load();
    // Keep the first time: a second unlock must not look like a new one.
    mice.entry(key.to_owned()).or_insert(now.as_secs());

    let path = Path::new(PLUGIN);
    let temp = path.with_extension("tmp");
    fs::create_dir_all(path.parent().unwrap())
        .and_then(|()| fs::write(&temp, render(&mice)))
        .and_then(|()| fs::rename(&temp, path))
        .map_err(|e| format!("{PLUGIN}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_round_trips() {
        let mice = Mice::from([("17ef:600e".into(), 100), ("10c4:0005".into(), 200)]);
        assert_eq!(parse(&render(&mice)), mice);
    }

    #[test]
    fn boost_is_live_only_after_login() {
        let mice = Mice::from([("17ef:600e".into(), 100)]);
        assert_eq!(state_in(&mice, "17ef:600e", 50), Boost::NextLogin);
        assert_eq!(state_in(&mice, "17ef:600e", 150), Boost::Live);
        assert_eq!(state_in(&mice, "ffff:0000", 150), Boost::Locked);
    }

    #[test]
    fn rejects_unsafe_ids() {
        for bad in ["17EF:600e", "17ef600e0", "\"]=1;--", "17ef:600e0", ""] {
            assert!(unlock(bad).is_err(), "{bad}");
        }
    }
}
