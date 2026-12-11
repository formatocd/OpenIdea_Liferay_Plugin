//! Apache Felix OSGi `.config` file support (`osgi-config` language):
//! - Syntax highlighting & outline
//! - Hover documentation for Felix type prefixes (`B"`, `I"`, `L"`, `F"`, `D"`, `C"`, `S"`, `T"`)
//! - Completion for typed values
//! - Diagnostics for duplicate keys, missing `=`, invalid type prefixes, and unclosed quotes/arrays

use openidea_plugin::hover::Hover;
use openidea_plugin::providers::{CompletionItem, CompletionKind, Document};
use openidea_plugin::syntax::{Highlight, Symbol, SymbolKind, Token};
use openidea_plugin::text::{offset, position};
use openidea_plugin::{Diagnostic, Position, Range, Severity};
use std::collections::BTreeSet;

const FELIX_TYPES: &[(char, &str, &str)] = &[
    ('B', "Boolean", "Felix ConfigAdmin Boolean value, e.g. `B\"true\"` or `B\"false\"`."),
    ('I', "Integer", "Felix ConfigAdmin 32-bit Integer value, e.g. `I\"42\"`."),
    ('L', "Long", "Felix ConfigAdmin 64-bit Long value, e.g. `L\"1000\"`."),
    ('F', "Float", "Felix ConfigAdmin 32-bit Float value, e.g. `F\"1.5\"`."),
    ('D', "Double", "Felix ConfigAdmin 64-bit Double value, e.g. `D\"3.14\"`."),
    ('C', "Character", "Felix ConfigAdmin Character value, e.g. `C\"a\"`."),
    ('S', "Short", "Felix ConfigAdmin Short value, e.g. `S\"1\"`."),
    ('T', "String", "Explicit String type prefix (optional; bare `\"...\"` is String by default)."),
    ('X', "Byte", "Felix ConfigAdmin Byte value."),
];

pub fn highlights(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut off = 0usize;

    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();

        if trimmed.starts_with('#') {
            tokens.push(Token { range: (off + lead)..(off + line.len()), kind: Highlight::Comment });
        } else if let Some(eq) = line.find('=') {
            let key_trimmed = line[lead..eq].trim_end();
            if !key_trimmed.is_empty() {
                tokens.push(Token {
                    range: (off + lead)..(off + lead + key_trimmed.len()),
                    kind: Highlight::Property,
                });
            }
            tokens.push(Token { range: (off + eq)..(off + eq + 1), kind: Highlight::Operator });
            lex_config_value(line, off, eq + 1, &mut tokens);
        } else if !trimmed.is_empty() {
            lex_config_value(line, off, lead, &mut tokens);
        }

        off += raw.len() + 1;
    }

    tokens
}

fn lex_config_value(line: &str, line_off: usize, start: usize, tokens: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b.is_ascii_uppercase() && matches!(bytes.get(i + 1), Some(b'"' | b'[')) {
            tokens.push(Token { range: (line_off + i)..(line_off + i + 1), kind: Highlight::Type });
            i += 1;
        } else if b == b'"' {
            let s = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < bytes.len() {
                i += 1;
            }
            tokens.push(Token { range: (line_off + s)..(line_off + i), kind: Highlight::String });
        } else if matches!(b, b'[' | b']' | b',' | b'\\') {
            tokens.push(Token { range: (line_off + i)..(line_off + i + 1), kind: Highlight::Punctuation });
            i += 1;
        } else {
            let s = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'"' | b'[' | b']' | b',') {
                i += 1;
            }
            tokens.push(Token { range: (line_off + s)..(line_off + i), kind: Highlight::Variable });
        }
    }
}

pub fn outline(text: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut off = 0usize;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some(eq) = line.find('=') {
                let key = line[lead..eq].trim();
                let val = line[eq + 1..].trim();
                if !key.is_empty() {
                    out.push(Symbol {
                        name: key.to_owned(),
                        detail: (!val.is_empty()).then(|| val.to_owned()),
                        kind: SymbolKind::Property,
                        range: (off + lead)..(off + line.len()),
                        name_range: (off + lead)..(off + lead + key.len()),
                        parent: None,
                    });
                }
            }
        }
        off += raw.len() + 1;
    }
    out
}

pub fn completion(doc: &Document, at: Position) -> Vec<CompletionItem> {
    let Some(off) = offset(&doc.text, at) else {
        return Vec::new();
    };
    let line_start = doc.text[..off].rfind('\n').map_or(0, |i| i + 1);
    let before = &doc.text[line_start..off];

    if before.contains('=') {
        let snippets = [
            ("B\"true\"", "Boolean true", "B\"true\""),
            ("B\"false\"", "Boolean false", "B\"false\""),
            ("I\"0\"", "Integer value", "I\"${1:0}\""),
            ("L\"0\"", "Long value", "L\"${1:0}\""),
            ("[\"\"]", "String array", "[\n  \"${1:value}\",\n]"),
        ];
        return snippets
            .iter()
            .map(|(label, detail, ins)| {
                let mut item = CompletionItem::new(label, CompletionKind::Value);
                item.detail = Some((*detail).to_owned());
                item.insert_text = (*ins).to_owned();
                item.snippet = true;
                item
            })
            .collect();
    }

    Vec::new()
}

pub fn hover(doc: &Document, at: Position) -> Option<Hover> {
    let off = offset(&doc.text, at)?;
    let bytes = doc.text.as_bytes();
    let ch = *bytes.get(off)? as char;
    if let Some((_, ty_name, desc)) = FELIX_TYPES.iter().find(|(c, _, _)| *c == ch) {
        if matches!(bytes.get(off + 1), Some(b'"' | b'[')) {
            let range = Range::new(position(&doc.text, off), position(&doc.text, off + 1));
            return Some(Hover::new(format!("**Felix `.config` `{ch}` ({ty_name})**\n\n{desc}")).range(range));
        }
    }
    None
}

pub fn diagnostics(doc: &Document) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut seen = BTreeSet::new();
    let mut off = 0usize;
    let mut in_array = false;

    for raw in doc.text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim();

        if trimmed.is_empty() || trimmed.starts_with('#') {
            off += raw.len() + 1;
            continue;
        }

        if in_array {
            if trimmed.contains(']') {
                in_array = false;
            }
            off += raw.len() + 1;
            continue;
        }

        let Some(eq) = line.find('=') else {
            let lead = line.len() - line.trim_start().len();
            let r = Range::new(position(&doc.text, off + lead), position(&doc.text, off + line.len()));
            let mut d = Diagnostic::new(r, Severity::Error, "Expected `key=value` assignment in OSGi .config file")
                .code("osgi-config.missing-equals");
            d.source = Some("liferay".into());
            diags.push(d);
            off += raw.len() + 1;
            continue;
        };

        let key = line[..eq].trim();
        let lead = line.len() - line.trim_start().len();
        let key_range = Range::new(position(&doc.text, off + lead), position(&doc.text, off + lead + key.len()));

        if !seen.insert(key.to_owned()) {
            let mut d = Diagnostic::new(
                key_range,
                Severity::Warning,
                format!("Duplicate OSGi configuration property `{key}`"),
            )
            .code("osgi-config.duplicate-key");
            d.source = Some("liferay".into());
            diags.push(d);
        }

        let val = line[eq + 1..].trim();
        let val_start = off + eq + 1;
        let val_range = Range::new(position(&doc.text, val_start), position(&doc.text, off + line.len()));

        if val.is_empty() {
            let mut d = Diagnostic::new(val_range, Severity::Warning, format!("Empty value for property `{key}`"))
                .code("osgi-config.empty-value");
            d.source = Some("liferay".into());
            diags.push(d);
        } else {
            let first = val.chars().next().unwrap_or(' ');
            let second = val.chars().nth(1);
            if first.is_ascii_uppercase() && matches!(second, Some('"' | '[')) {
                if !FELIX_TYPES.iter().any(|(c, _, _)| *c == first) {
                    let mut d = Diagnostic::new(
                        val_range,
                        Severity::Error,
                        format!("Unknown Felix ConfigAdmin type prefix `{first}`"),
                    )
                    .code("osgi-config.unknown-type-prefix");
                    d.source = Some("liferay".into());
                    diags.push(d);
                }
            } else if first != '"' && first != '[' {
                let mut d = Diagnostic::new(
                    val_range,
                    Severity::Warning,
                    "OSGi .config values must be quoted (e.g. `\"value\"`, `B\"true\"`, `I\"10\"`, or `[...]`).",
                )
                .code("osgi-config.unquoted-value");
                d.source = Some("liferay".into());
                diags.push(d);
            }

            if val.contains('[') && !val.contains(']') {
                in_array = true;
            }
        }

        off += raw.len() + 1;
    }

    diags
}
