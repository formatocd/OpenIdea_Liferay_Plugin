//! Liferay `Language*.properties`, `portal-ext.properties`, and `gradle.properties` support:
//! - Diagnostics for `Language.properties` (duplicate keys, unescaped single quotes with `{0}` MessageFormat placeholders)
//! - Hover & Completion for common `liferay.workspace.*` keys in `gradle.properties` and `portal-ext.properties`
//! - Java `LanguageUtil.get(..., "key")` / `LanguageUtil.format(..., "key", ...)` Go to Definition & Completion

use openidea_plugin::hover::Hover;
use openidea_plugin::providers::{CompletionItem, CompletionKind, Document};
use openidea_plugin::text::{offset, position};
use openidea_plugin::{Diagnostic, Location, Position, Range, Severity, host};
use std::collections::{BTreeMap, BTreeSet};

const LIFERAY_GRADLE_PROPS: &[(&str, &str)] = &[
    (
        "liferay.workspace.product",
        "Target Liferay DXP / Portal product key (e.g. `dxp-2024.q4.0` or `portal-7.4-ga125`).",
    ),
    (
        "liferay.workspace.bundle.url",
        "Custom URL or path to the Liferay Tomcat/WildFly bundle archive.",
    ),
    (
        "liferay.workspace.home.dir",
        "Directory where `initBundle` extracts the Liferay bundle (default: `bundles`).",
    ),
    (
        "liferay.workspace.modules.dir",
        "Root folder for OSGi modules (default: `modules`).",
    ),
    (
        "liferay.workspace.target.platform.version",
        "Explicit Liferay Target Platform BOM version (normally inferred from `liferay.workspace.product`).",
    ),
    (
        "liferay.workspace.docker.image.liferay",
        "Docker image tag used by `createDockerContainer` / `startDockerContainer`.",
    ),
];

pub fn is_language_properties(path: &str) -> bool {
    let norm = path.replace('\\', "/");
    let file = norm.rsplit('/').next().unwrap_or(&norm);
    file == "Language.properties" || (file.starts_with("Language_") && file.ends_with(".properties"))
}

pub fn is_gradle_properties(path: &str) -> bool {
    let norm = path.replace('\\', "/");
    norm.ends_with("/gradle.properties") || norm == "gradle.properties"
}

/// Live diagnostics for `Language*.properties`.
pub fn diagnostics(doc: &Document) -> Vec<Diagnostic> {
    if !is_language_properties(&doc.path) {
        return Vec::new();
    }

    let mut diags = Vec::new();
    let mut seen = BTreeSet::new();
    let mut off = 0usize;

    for raw in doc.text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            off += raw.len() + 1;
            continue;
        }
        if let Some(eq) = line.find('=') {
            let key = line[..eq].trim();
            let val = line[eq + 1..].trim();
            let lead = line.len() - line.trim_start().len();
            let key_range = Range::new(position(&doc.text, off + lead), position(&doc.text, off + lead + key.len()));

            if !seen.insert(key.to_owned()) {
                let mut d = Diagnostic::new(
                    key_range,
                    Severity::Warning,
                    format!("Duplicate language key `{key}`"),
                )
                .code("liferay.language.duplicate-key");
                d.source = Some("liferay".into());
                diags.push(d);
            }

            // Java MessageFormat drops single apostrophes when `{0}` placeholders exist
            if val.contains("{0}") && has_unescaped_single_quote(val) {
                let val_range = Range::new(position(&doc.text, off + eq + 1), position(&doc.text, off + line.len()));
                let mut d = Diagnostic::new(
                    val_range,
                    Severity::Warning,
                    "Single quote `'` in a MessageFormat value with `{0}` must be escaped as `''`",
                )
                .code("liferay.language.unescaped-quote");
                d.source = Some("liferay".into());
                diags.push(d);
            }
        }
        off += raw.len() + 1;
    }

    diags
}

fn has_unescaped_single_quote(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            if bytes.get(i + 1) == Some(&b'\'') {
                i += 2;
            } else {
                return true;
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Hover documentation for `liferay.workspace.*` keys in `gradle.properties`.
pub fn hover_properties(doc: &Document, at: Position) -> Option<Hover> {
    if !is_gradle_properties(&doc.path) {
        return None;
    }
    let off = offset(&doc.text, at)?;
    let line_start = doc.text[..off].rfind('\n').map_or(0, |i| i + 1);
    let line_end = doc.text[line_start..].find('\n').map_or(doc.text.len(), |i| line_start + i);
    let line = &doc.text[line_start..line_end];
    let key = line.split_once('=').map_or(line.trim(), |(k, _)| k.trim());
    LIFERAY_GRADLE_PROPS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(k, desc)| Hover::new(format!("**`{k}`**\n\n{desc}")))
}

/// Completion for `liferay.workspace.*` keys and `liferay.workspace.product=` values in `gradle.properties`.
pub fn completion_properties(doc: &Document, at: Position) -> Vec<CompletionItem> {
    if !is_gradle_properties(&doc.path) {
        return Vec::new();
    }
    let Some(off) = offset(&doc.text, at) else {
        return Vec::new();
    };
    let line_start = doc.text[..off].rfind('\n').map_or(0, |i| i + 1);
    let before = &doc.text[line_start..off];
    if let Some((key, val)) = before.split_once('=') {
        if key.trim() == "liferay.workspace.product" {
            let typed = val.trim();
            return crate::releases::cached_releases()
                .into_iter()
                .filter(|r| typed.is_empty() || r.release_key.contains(typed))
                .take(100)
                .map(|r| {
                    let mut item = CompletionItem::new(&r.release_key, CompletionKind::Value);
                    item.detail = Some(r.product_version);
                    item
                })
                .collect();
        }
        return Vec::new();
    }
    let typed = before.trim();
    LIFERAY_GRADLE_PROPS
        .iter()
        .filter(|(k, _)| typed.is_empty() || k.contains(typed))
        .map(|(k, desc)| {
            let mut item = CompletionItem::new(k, CompletionKind::Property);
            item.documentation = Some((*desc).to_owned());
            item.insert_text = format!("{k}=");
            item
        })
        .collect()
}

/// Extracts the string literal key at `at` if inside `LanguageUtil.get(..., "key")` or `LanguageUtil.format(..., "key"`.
pub fn language_key_at(text: &str, at: Position) -> Option<(String, Range)> {
    let off = offset(text, at)?;
    let line_start = text[..off].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[line_start..].find('\n').map_or(text.len(), |i| line_start + i);
    let line = &text[line_start..line_end];
    if !line.contains("LanguageUtil.") {
        return None;
    }

    let col = off - line_start;
    let bytes = line.as_bytes();
    let mut left = col.min(bytes.len());
    while left > 0 && bytes[left - 1] != b'"' {
        left -= 1;
    }
    if left == 0 {
        return None;
    }
    let mut right = col.min(bytes.len());
    while right < bytes.len() && bytes[right] != b'"' {
        right += 1;
    }
    if right >= bytes.len() {
        return None;
    }
    let key = line[left..right].to_owned();
    if key.is_empty() {
        return None;
    }
    let range = Range::new(position(text, line_start + left), position(text, line_start + right));
    Some((key, range))
}

/// Collects all `key=value` entries from `Language.properties` files in the project.
fn collect_language_keys(project: &openidea_plugin::Project) -> BTreeMap<String, (String, String, Range)> {
    let mut map = BTreeMap::new();
    let Ok(files) = project.find_files("**/Language.properties", 32) else {
        return map;
    };
    for path in files {
        let Ok(text) = project.read_file(&path) else { continue };
        let mut off = 0usize;
        for raw in text.split('\n') {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                if let Some(eq) = line.find('=') {
                    let key = line[..eq].trim();
                    let val = line[eq + 1..].trim();
                    let lead = line.len() - line.trim_start().len();
                    let range = Range::new(position(&text, off + lead), position(&text, off + lead + key.len()));
                    map.entry(key.to_owned()).or_insert((path.clone(), val.to_owned(), range));
                }
            }
            off += raw.len() + 1;
        }
    }
    map
}

/// Go to Definition from Java `LanguageUtil.get(..., "my-key")` to `Language.properties`.
pub fn definition_in_java(doc: &Document, at: Position) -> Vec<Location> {
    let Some((key, _)) = language_key_at(&doc.text, at) else {
        return Vec::new();
    };
    let Some(project) = host::project_of(&doc.path) else {
        return Vec::new();
    };
    let keys = collect_language_keys(&project);
    keys.get(&key)
        .map(|(path, _, range)| vec![Location { path: path.clone(), range: *range }])
        .unwrap_or_default()
}

/// Hover preview of a `Language.properties` value in Java `LanguageUtil.get(..., "my-key")`.
pub fn hover_in_java(doc: &Document, at: Position) -> Option<Hover> {
    let (key, range) = language_key_at(&doc.text, at)?;
    let project = host::project_of(&doc.path)?;
    let keys = collect_language_keys(&project);
    let (path, val, _) = keys.get(&key)?;
    Some(Hover::new(format!("**Liferay Language Key** `{key}`\n\n> {val}\n\nDefined in `{path}`")).range(range))
}

/// Completion of `Language.properties` keys inside Java `LanguageUtil.get(..., "...")`.
pub fn completion_in_java(doc: &Document, at: Position) -> Vec<CompletionItem> {
    let Some(off) = offset(&doc.text, at) else {
        return Vec::new();
    };
    let line_start = doc.text[..off].rfind('\n').map_or(0, |i| i + 1);
    let before = &doc.text[line_start..off];
    if !before.contains("LanguageUtil.") || before.matches('"').count() % 2 == 0 {
        return Vec::new();
    }
    let Some(project) = host::project_of(&doc.path) else {
        return Vec::new();
    };
    let typed = before.rsplit_once('"').map_or("", |(_, tail)| tail);
    let keys = collect_language_keys(&project);
    keys.into_iter()
        .filter(|(k, _)| typed.is_empty() || k.contains(typed))
        .take(100)
        .map(|(k, (_, val, _))| {
            let mut item = CompletionItem::new(&k, CompletionKind::Text);
            item.detail = Some(val);
            item
        })
        .collect()
}
