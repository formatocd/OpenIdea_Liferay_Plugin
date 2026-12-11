//! Official Liferay releases catalog (`https://releases-cdn.liferay.com/releases.json`),
//! matching Liferay IDE (Eclipse), Liferay IntelliJ Plugin, and Blade CLI.
//!
//! Resolution order:
//! 1. Cached JSON in `host::storage` (refreshed via `host::fetch` when `net:releases-cdn.liferay.com` is granted)
//! 2. `blade init --list` / `blade init --list --all` fallback when offline or without network grant
//! 3. Built-in fallback list

use openidea_plugin::host::Command;
use openidea_plugin::{HttpRequest, host};
use serde::Deserialize;

pub const RELEASES_URL: &str = "https://releases-cdn.liferay.com/releases.json";
const STORAGE_KEY: &str = "liferay.releases.json.v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiferayRelease {
    pub release_key: String,
    pub product: String,
    pub product_version: String,
    pub product_group_version: String,
    pub target_platform_version: String,
    pub promoted: bool,
}

#[derive(Deserialize)]
struct RawRelease {
    #[serde(rename = "releaseKey", default)]
    release_key: String,
    #[serde(default)]
    product: String,
    #[serde(rename = "productVersion", default)]
    product_version: String,
    #[serde(rename = "productGroupVersion", default)]
    product_group_version: String,
    #[serde(rename = "targetPlatformVersion", default)]
    target_platform_version: String,
    #[serde(default)]
    promoted: PromotedVal,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PromotedVal {
    Bool(bool),
    Str(String),
}

impl Default for PromotedVal {
    fn default() -> Self {
        Self::Bool(false)
    }
}

impl PromotedVal {
    fn is_true(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Str(s) => s.eq_ignore_ascii_case("true"),
        }
    }
}

/// Parses Liferay's official `releases.json` payload.
pub fn parse_releases_json(json: &str) -> Vec<LiferayRelease> {
    let Ok(raw) = serde_json::from_str::<Vec<RawRelease>>(json) else {
        return Vec::new();
    };
    raw.into_iter()
        .filter(|r| !r.release_key.trim().is_empty())
        .map(|r| LiferayRelease {
            release_key: r.release_key,
            product: r.product,
            product_version: r.product_version,
            product_group_version: r.product_group_version,
            target_platform_version: r.target_platform_version,
            promoted: r.promoted.is_true(),
        })
        .collect()
}

/// Parses `blade init --list` (or `blade init --list --all`) stdout lines.
pub fn parse_blade_list_output(stdout: &str) -> Vec<LiferayRelease> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(' ') && (l.starts_with("dxp-") || l.starts_with("portal-") || l.starts_with("commerce-")))
        .map(|key| {
            let product = key.split('-').next().unwrap_or("portal").to_owned();
            LiferayRelease {
                release_key: key.to_owned(),
                product: product.clone(),
                product_version: key.to_owned(),
                product_group_version: String::new(),
                target_platform_version: String::new(),
                promoted: true,
            }
        })
        .collect()
}

/// Built-in fallback list when offline and `blade` is unavailable.
pub fn builtin_releases() -> Vec<LiferayRelease> {
    let entries = [
        ("dxp-2025.q1.0", "dxp", "DXP 2025.Q1.0", true),
        ("dxp-2024.q4.0", "dxp", "DXP 2024.Q4.0", true),
        ("dxp-2024.q3.0", "dxp", "DXP 2024.Q3.0", true),
        ("portal-7.4-ga129", "portal", "Portal 7.4 CE GA129", true),
        ("portal-7.4-ga125", "portal", "Portal 7.4 CE GA125", true),
        ("dxp-7.3-u36", "dxp", "DXP 7.3 Update 36", true),
        ("portal-7.3-ga8", "portal", "Portal 7.3 CE GA8", true),
    ];
    entries
        .into_iter()
        .map(|(k, p, v, promoted)| LiferayRelease {
            release_key: k.to_owned(),
            product: p.to_owned(),
            product_version: v.to_owned(),
            product_group_version: String::new(),
            target_platform_version: String::new(),
            promoted,
        })
        .collect()
}

/// Returns cached releases without performing network/process I/O (safe for editor completion).
pub fn cached_releases() -> Vec<LiferayRelease> {
    if let Ok(Some(json)) = host::storage::get(STORAGE_KEY) {
        let parsed = parse_releases_json(&json);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    builtin_releases()
}

/// Fetches the live catalog from `https://releases-cdn.liferay.com/releases.json`
/// (caching it in plugin storage), falling back to `blade init --list` and finally the built-in list.
pub fn fetch_releases(include_all: bool) -> (Vec<LiferayRelease>, &'static str) {
    // 1. Try official Liferay CDN releases.json
    let req = HttpRequest {
        method: "GET".to_owned(),
        url: RELEASES_URL.to_owned(),
        headers: vec![("Accept".to_owned(), "application/json".to_owned())],
        body: None,
        timeout_ms: Some(5000),
    };
    if let Ok(resp) = host::fetch(&req) {
        if (200..300).contains(&resp.status) {
            if let Ok(body) = String::from_utf8(resp.body) {
                let parsed = parse_releases_json(&body);
                if !parsed.is_empty() {
                    let _ = host::storage::set(STORAGE_KEY, &body);
                    return (parsed, "releases-cdn.liferay.com");
                }
            }
        }
    }

    // 2. Try cached releases.json from storage
    if let Ok(Some(json)) = host::storage::get(STORAGE_KEY) {
        let parsed = parse_releases_json(&json);
        if !parsed.is_empty() {
            return (parsed, "cached releases.json");
        }
    }

    // 3. Try `blade init --list [--all]`
    let mut cmd = Command::new("blade").arg("init").arg("--list");
    if include_all {
        cmd = cmd.arg("--all");
    }
    if let Ok(out) = host::run_command(&cmd, None, None) {
        if out.status == Some(0) {
            let parsed = parse_blade_list_output(&out.stdout);
            if !parsed.is_empty() {
                return (parsed, "blade init --list");
            }
        }
    }

    // 4. Built-in fallback
    (builtin_releases(), "built-in fallback")
}
