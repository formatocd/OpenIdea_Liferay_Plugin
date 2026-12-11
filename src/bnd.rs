//! OSGi `bnd.bnd` language support:
//! - Syntax highlighting, structure outline and multi-line folding (`SyntaxProvider`)
//! - Completion for standard OSGi, Bnd instruction (`-...`), and Liferay headers
//! - Hover documentation
//! - Live diagnostics (missing required headers, duplicates, invalid version, wildcard imports)
//! - Quick-fix code actions (add missing `Bundle-Version` or `Bundle-SymbolicName`)

use openidea_plugin::hover::Hover;
use openidea_plugin::providers::{CodeAction, CompletionItem, CompletionKind, Document};
use openidea_plugin::syntax::{Fold, FoldKind, Highlight, Symbol, SymbolKind, Token};
use openidea_plugin::text::{offset, position};
use openidea_plugin::{Diagnostic, Position, Range, Severity, TextEdit};
use std::collections::BTreeMap;

pub struct BndHeaderDoc {
    pub name: &'static str,
    pub detail: &'static str,
    pub doc: &'static str,
    pub snippet: &'static str,
}

/// Standard OSGi, Bnd, and Liferay `bnd.bnd` headers and instructions.
pub const BND_HEADERS: &[BndHeaderDoc] = &[
    BndHeaderDoc {
        name: "Bundle-Name",
        detail: "OSGi header",
        doc: "Human-readable display name of the OSGi bundle (e.g. `Liferay Sample Portlet`).",
        snippet: "Bundle-Name: ${1:My Module}",
    },
    BndHeaderDoc {
        name: "Bundle-SymbolicName",
        detail: "OSGi header (required)",
        doc: "Unique identifier of the bundle in the OSGi framework (e.g. `com.acme.my.module`).",
        snippet: "Bundle-SymbolicName: ${1:com.acme.module}",
    },
    BndHeaderDoc {
        name: "Bundle-Version",
        detail: "OSGi header (required)",
        doc: "Semantic version of the bundle in `major.minor.micro[.qualifier]` format (e.g. `1.0.0`).",
        snippet: "Bundle-Version: ${1:1.0.0}",
    },
    BndHeaderDoc {
        name: "Bundle-Activator",
        detail: "OSGi header",
        doc: "Fully qualified class name implementing `org.osgi.framework.BundleActivator`.",
        snippet: "Bundle-Activator: ${1:com.acme.Activator}",
    },
    BndHeaderDoc {
        name: "Bundle-Description",
        detail: "OSGi header",
        doc: "Short description of the bundle.",
        snippet: "Bundle-Description: ${1:Description}",
    },
    BndHeaderDoc {
        name: "Bundle-Vendor",
        detail: "OSGi header",
        doc: "Vendor or organization providing the bundle.",
        snippet: "Bundle-Vendor: ${1:ACME}",
    },
    BndHeaderDoc {
        name: "Export-Package",
        detail: "OSGi header",
        doc: "Comma-separated list of Java packages exported by this bundle to other OSGi bundles.",
        snippet: "Export-Package: ${1:com.acme.api}",
    },
    BndHeaderDoc {
        name: "Import-Package",
        detail: "OSGi header",
        doc: "Customizes packages imported by the bundle. Use `!pkg.*` to exclude optional transitive imports.",
        snippet: "Import-Package: \\\n\t!${1:unused.package.*},\\\n\t*",
    },
    BndHeaderDoc {
        name: "Private-Package",
        detail: "Bnd header",
        doc: "Packages included inside the bundle JAR but not exported.",
        snippet: "Private-Package: ${1:com.acme.internal}",
    },
    BndHeaderDoc {
        name: "Fragment-Host",
        detail: "OSGi Fragment header",
        doc: "Attaches this fragment bundle to a host bundle (commonly used in Liferay for JSP overrides).",
        snippet: "Fragment-Host: ${1:com.liferay.login.web};bundle-version=\"${2:5.0.0}\"",
    },
    BndHeaderDoc {
        name: "Web-ContextPath",
        detail: "OSGi WAB / Liferay header",
        doc: "Servlet context path for web resources (JSPs, static assets) in a Liferay web module.",
        snippet: "Web-ContextPath: /${1:my-portlet}",
    },
    BndHeaderDoc {
        name: "Provide-Capability",
        detail: "OSGi capability header",
        doc: "Declares OSGi capabilities provided by this bundle (e.g. `liferay.resource.bundle`).",
        snippet: "Provide-Capability: ${1:osgi.service;objectClass:List<String>=\"com.acme.Service\"}",
    },
    BndHeaderDoc {
        name: "Require-Capability",
        detail: "OSGi capability header",
        doc: "Declares OSGi capabilities required by this bundle.",
        snippet: "Require-Capability: ${1:osgi.extender;filter:=\"(&(osgi.extender=osgi.component)(version>=1.3))\"}",
    },
    BndHeaderDoc {
        name: "Liferay-Service",
        detail: "Liferay Service Builder header",
        doc: "Marks the bundle as a Liferay Service Builder module (`true`).",
        snippet: "Liferay-Service: true",
    },
    BndHeaderDoc {
        name: "Liferay-Require-SchemaVersion",
        detail: "Liferay Upgrade / Service Builder header",
        doc: "Database schema version required by this bundle before its services activate.",
        snippet: "Liferay-Require-SchemaVersion: ${1:1.0.0}",
    },
    BndHeaderDoc {
        name: "Liferay-Configuration-Path",
        detail: "Liferay Configuration header",
        doc: "Path inside the bundle containing default OSGi configuration files.",
        snippet: "Liferay-Configuration-Path: /configuration",
    },
    BndHeaderDoc {
        name: "Liferay-JS-Config",
        detail: "Liferay Frontend header",
        doc: "Path to the AMD/JS configuration file (e.g. `/META-INF/resources/js/config.js`).",
        snippet: "Liferay-JS-Config: /META-INF/resources/js/config.js",
    },
    BndHeaderDoc {
        name: "Liferay-Releng-Module-Group-Description",
        detail: "Liferay Release Engineering header",
        doc: "Description of the module group.",
        snippet: "Liferay-Releng-Module-Group-Description: ${1:}",
    },
    BndHeaderDoc {
        name: "Liferay-Releng-Module-Group-Title",
        detail: "Liferay Release Engineering header",
        doc: "Title of the module group.",
        snippet: "Liferay-Releng-Module-Group-Title: ${1:}",
    },
    BndHeaderDoc {
        name: "-includeresource",
        detail: "Bnd instruction",
        doc: "Includes external resources or JARs into the bundle (e.g. `@lib.jar` or `META-INF/resources=src/main/resources/...`).",
        snippet: "-includeresource: ${1:@dependency.jar}",
    },
    BndHeaderDoc {
        name: "-jsp",
        detail: "Liferay Bnd instruction",
        doc: "File patterns analyzed by Liferay's JSP analyzer plugin (typically `*.jsp,*.jspf`).",
        snippet: "-jsp: *.jsp,*.jspf",
    },
    BndHeaderDoc {
        name: "-metatype",
        detail: "Bnd instruction",
        doc: "Controls OSGi Metatype XML generation for `@Meta.OCD` interfaces (e.g. `*`).",
        snippet: "-metatype: *",
    },
    BndHeaderDoc {
        name: "-dsannotations-options",
        detail: "Bnd instruction",
        doc: "Declarative Services annotation processing options (e.g. `inherit` for Service Builder).",
        snippet: "-dsannotations-options: inherit",
    },
    BndHeaderDoc {
        name: "-sources",
        detail: "Bnd instruction",
        doc: "Include source files in the generated bundle (`true` or `false`).",
        snippet: "-sources: true",
    },
    BndHeaderDoc {
        name: "-plugin.jsp",
        detail: "Liferay Bnd instruction",
        doc: "Enables Liferay's `JspAnalyzerPlugin` for JSP fragments/modules.",
        snippet: "-plugin.jsp: com.liferay.ant.bnd.jsp.JspAnalyzerPlugin",
    },
    BndHeaderDoc {
        name: "-fixupmessages",
        detail: "Bnd instruction",
        doc: "Suppresses or downgrades specific Bnd build warnings/errors.",
        snippet: "-fixupmessages: \"${1:pattern}\";is:=ignore",
    },
    BndHeaderDoc {
        name: "-exportcontents",
        detail: "Bnd instruction",
        doc: "Exports packages already present in the bundle without pulling them from the classpath.",
        snippet: "-exportcontents: ${1:com.acme.api}",
    },
    BndHeaderDoc {
        name: "-conditionalpackage",
        detail: "Bnd instruction",
        doc: "Copies matching packages into the bundle only if referenced by bundle classes.",
        snippet: "-conditionalpackage: ${1:com.acme.util.*}",
    },
    BndHeaderDoc {
        name: "-contract",
        detail: "Bnd instruction",
        doc: "Controls OSGi portable contract requirements (e.g. `JavaServlet`, `JavaPortlet`).",
        snippet: "-contract: *",
    },
];

/// Parsed `bnd.bnd` header entry (possibly spanning continuation lines ending with `\`).
#[derive(Clone, Debug)]
pub struct BndEntry {
    pub key: String,
    pub key_start: usize,
    pub key_end: usize,
    pub value: String,
    pub val_start: usize,
    pub val_end: usize,
    pub start_line: u32,
    pub end_line: u32,
}

pub fn parse_entries(text: &str) -> Vec<BndEntry> {
    let mut entries = Vec::new();
    let mut offset_acc = 0usize;
    let mut line_idx = 0u32;
    let lines: Vec<&str> = text.split('\n').collect();
    let mut i = 0;

    while i < lines.len() {
        let raw_line = lines[i];
        let line_len = raw_line.len();
        let line_clean = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line_clean.trim_start();
        let leading = line_clean.len() - trimmed.len();

        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some(colon) = trimmed.find([':', '=']) {
                let key_raw = &trimmed[..colon];
                let key = key_raw.trim_end();
                if !key.is_empty() && !key.contains(char::is_whitespace) {
                    let key_start = offset_acc + leading;
                    let key_end = key_start + key.len();
                    let val_start = offset_acc + leading + colon + 1;

                    let mut end_line = line_idx;
                    let mut val_end = offset_acc + line_clean.len();
                    let mut value = trimmed[colon + 1..].trim().to_owned();

                    let mut cur_off = offset_acc + line_len + 1;
                    let mut cur_line = line_clean;
                    while cur_line.trim_end().ends_with('\\') && i + 1 < lines.len() {
                        i += 1;
                        line_idx += 1;
                        end_line = line_idx;
                        let next_raw = lines[i];
                        let next_clean = next_raw.strip_suffix('\r').unwrap_or(next_raw);
                        if value.ends_with('\\') {
                            value.pop();
                        }
                        value.push(' ');
                        value.push_str(next_clean.trim());
                        val_end = cur_off + next_clean.len();
                        cur_off += next_raw.len() + 1;
                        cur_line = next_clean;
                    }

                    entries.push(BndEntry {
                        key: key.to_owned(),
                        key_start,
                        key_end,
                        value: value.trim().to_owned(),
                        val_start,
                        val_end,
                        start_line: line_idx,
                        end_line,
                    });
                    offset_acc = cur_off;
                    i += 1;
                    line_idx += 1;
                    continue;
                }
            }
        }

        offset_acc += line_len + 1;
        i += 1;
        line_idx += 1;
    }

    // Recompute accurate start_line from key_start
    for entry in &mut entries {
        entry.start_line = position(text, entry.key_start).line;
    }

    entries
}

/// Syntax highlighting for `bnd.bnd`.
pub fn highlights(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut off = 0usize;

    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();

        if trimmed.starts_with('#') {
            tokens.push(Token { range: (off + lead)..(off + line.len()), kind: Highlight::Comment });
        } else if !trimmed.is_empty() {
            let mut val_start_in_line = lead;
            if let Some(sep) = trimmed.find([':', '=']) {
                let key_part = &trimmed[..sep];
                if !key_part.trim().is_empty() && !key_part.trim().contains(char::is_whitespace) {
                    let key_end = lead + key_part.trim_end().len();
                    let kind = if trimmed.starts_with('-') {
                        Highlight::Keyword
                    } else if trimmed.starts_with("Liferay-") {
                        Highlight::Attribute
                    } else {
                        Highlight::Property
                    };
                    tokens.push(Token { range: (off + lead)..(off + key_end), kind });
                    tokens.push(Token { range: (off + lead + sep)..(off + lead + sep + 1), kind: Highlight::Operator });
                    val_start_in_line = lead + sep + 1;
                }
            }
            lex_value_tokens(line, off, val_start_in_line, &mut tokens);
        }

        off += raw_line.len() + 1;
    }

    tokens
}

fn lex_value_tokens(line: &str, line_off: usize, start: usize, tokens: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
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
        } else if b == b'$' && i + 1 < bytes.len() && matches!(bytes[i + 1], b'{' | b'(' | b'[') {
            let open = bytes[i + 1];
            let close = match open {
                b'{' => b'}',
                b'(' => b')',
                _ => b']',
            };
            let s = i;
            i += 2;
            while i < bytes.len() && bytes[i] != close {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            tokens.push(Token { range: (line_off + s)..(line_off + i), kind: Highlight::Macro });
        } else if b == b'\\' && i + 1 == bytes.len() {
            tokens.push(Token { range: (line_off + i)..(line_off + i + 1), kind: Highlight::Escape });
            i += 1;
        } else if matches!(b, b',' | b';' | b'=') {
            tokens.push(Token { range: (line_off + i)..(line_off + i + 1), kind: Highlight::Punctuation });
            i += 1;
        } else if b == b'!' || b == b'*' {
            tokens.push(Token { range: (line_off + i)..(line_off + i + 1), kind: Highlight::Operator });
            i += 1;
        } else {
            let s = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'"' | b',' | b';' | b'=' | b'\\' | b'$')
            {
                i += 1;
            }
            let word = &line[s..i];
            let kind = if word == "true" || word == "false" {
                Highlight::Constant
            } else if word.chars().all(|c| c.is_ascii_digit() || c == '.') && word.chars().any(|c| c.is_ascii_digit()) {
                Highlight::Number
            } else if word.contains('.') {
                Highlight::Namespace
            } else {
                Highlight::Variable
            };
            tokens.push(Token { range: (line_off + s)..(line_off + i), kind });
        }
    }
}

/// Structure view outline for `bnd.bnd`.
pub fn outline(text: &str) -> Vec<Symbol> {
    parse_entries(text)
        .into_iter()
        .map(|e| Symbol {
            name: e.key.clone(),
            detail: if e.value.len() > 48 {
                Some(format!("{}…", &e.value[..48]))
            } else if !e.value.is_empty() {
                Some(e.value.clone())
            } else {
                None
            },
            kind: if e.key.starts_with('-') { SymbolKind::Macro } else { SymbolKind::Property },
            range: e.key_start..e.val_end,
            name_range: e.key_start..e.key_end,
            parent: None,
        })
        .collect()
}

/// Multi-line folding for `bnd.bnd` entries spanning `\` continuations.
pub fn folding(text: &str) -> Vec<Fold> {
    parse_entries(text)
        .into_iter()
        .filter(|e| e.end_line > e.start_line)
        .map(|e| Fold { start_line: e.start_line, end_line: e.end_line, kind: FoldKind::Region })
        .collect()
}

/// Completion for `bnd.bnd` headers and common values.
pub fn completion(doc: &Document, at: Position) -> Vec<CompletionItem> {
    let Some(off) = offset(&doc.text, at) else {
        return Vec::new();
    };
    let line_start = doc.text[..off].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &doc.text[line_start..off];

    // If the line already has a colon, offer contextual value completions
    if let Some((key, val_prefix)) = prefix.split_once(':') {
        let key = key.trim();
        let val = val_prefix.trim();
        return match key {
            "Liferay-Service" | "-sources" => ["true", "false"]
                .iter()
                .filter(|v| v.starts_with(val))
                .map(|v| CompletionItem::new(v, CompletionKind::Constant))
                .collect(),
            "-dsannotations-options" => ["inherit", "felixExtensions", "extender", "nocapabilities"]
                .iter()
                .filter(|v| v.starts_with(val))
                .map(|v| CompletionItem::new(v, CompletionKind::Keyword))
                .collect(),
            "-jsp" => vec![CompletionItem::new("*.jsp,*.jspf", CompletionKind::Value)],
            _ => Vec::new(),
        };
    }

    let typed = prefix.trim_start();
    let replace_range = Range::new(position(&doc.text, line_start + (prefix.len() - typed.len())), at);

    BND_HEADERS
        .iter()
        .filter(|h| typed.is_empty() || h.name.to_ascii_lowercase().contains(&typed.to_ascii_lowercase()))
        .map(|h| {
            let mut item = CompletionItem::new(
                h.name,
                if h.name.starts_with('-') { CompletionKind::Keyword } else { CompletionKind::Property },
            );
            item.detail = Some(h.detail.to_owned());
            item.documentation = Some(h.doc.to_owned());
            item.insert_text = h.snippet.to_owned();
            item.snippet = true;
            item.replace = Some(replace_range);
            item
        })
        .collect()
}

/// Hover documentation for `bnd.bnd` header keys.
pub fn hover(doc: &Document, at: Position) -> Option<Hover> {
    let off = offset(&doc.text, at)?;
    for entry in parse_entries(&doc.text) {
        if off >= entry.key_start && off <= entry.key_end {
            if let Some(info) = BND_HEADERS.iter().find(|h| h.name == entry.key) {
                let md = format!("**{}** (*{}*)\n\n{}", info.name, info.detail, info.doc);
                let range = Range::new(position(&doc.text, entry.key_start), position(&doc.text, entry.key_end));
                return Some(Hover::new(md).range(range));
            }
        }
    }
    None
}

/// Live diagnostics for `bnd.bnd`.
pub fn diagnostics(doc: &Document) -> Vec<Diagnostic> {
    let entries = parse_entries(&doc.text);
    let mut diags = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();

    for entry in &entries {
        let key_range = Range::new(position(&doc.text, entry.key_start), position(&doc.text, entry.key_end));
        if seen.insert(entry.key.clone(), entry.key_start).is_some() {
            let mut d = Diagnostic::new(
                key_range,
                Severity::Warning,
                format!("Duplicate bnd header `{}`", entry.key),
            )
            .code("bnd.duplicate-header");
            d.source = Some("liferay".into());
            diags.push(d);
        }

        if entry.key == "Bundle-Version" && !entry.value.is_empty() && !entry.value.starts_with('$') {
            if !is_valid_osgi_version(&entry.value) {
                let val_range = Range::new(position(&doc.text, entry.val_start), position(&doc.text, entry.val_end));
                let mut d = Diagnostic::new(
                    val_range,
                    Severity::Error,
                    format!(
                        "Invalid OSGi Bundle-Version `{}` (expected major.minor.micro[.qualifier])",
                        entry.value
                    ),
                )
                .code("bnd.invalid-version");
                d.source = Some("liferay".into());
                diags.push(d);
            }
        }

        if entry.key == "Fragment-Host" && !entry.value.contains("bundle-version") {
            let val_range = Range::new(position(&doc.text, entry.val_start), position(&doc.text, entry.val_end));
            let mut d = Diagnostic::new(
                val_range,
                Severity::Warning,
                "Liferay JSP fragments should specify `;bundle-version=\"...\"` on Fragment-Host",
            )
            .code("bnd.fragment-host-version");
            d.source = Some("liferay".into());
            diags.push(d);
        }
    }

    if !seen.contains_key("Bundle-SymbolicName") {
        let mut d = Diagnostic::new(
            Range::new(Position::new(0, 0), Position::new(0, 0)),
            Severity::Warning,
            "Missing `Bundle-SymbolicName` header in bnd.bnd",
        )
        .code("bnd.missing-symbolic-name");
        d.source = Some("liferay".into());
        diags.push(d);
    }

    if !seen.contains_key("Bundle-Version") {
        let mut d = Diagnostic::new(
            Range::new(Position::new(0, 0), Position::new(0, 0)),
            Severity::Warning,
            "Missing `Bundle-Version` header in bnd.bnd",
        )
        .code("bnd.missing-version");
        d.source = Some("liferay".into());
        diags.push(d);
    }

    diags
}

/// Quick fixes for missing `Bundle-SymbolicName` or `Bundle-Version`.
pub fn code_actions(doc: &Document) -> Vec<CodeAction> {
    let entries = parse_entries(&doc.text);
    let has_bsn = entries.iter().any(|e| e.key == "Bundle-SymbolicName");
    let has_ver = entries.iter().any(|e| e.key == "Bundle-Version");
    let mut actions = Vec::new();

    if !has_bsn {
        let inferred = infer_symbolic_name(&doc.path);
        actions.push(CodeAction {
            title: format!("Add `Bundle-SymbolicName: {inferred}`"),
            kind: Some("quickfix".into()),
            preferred: true,
            edits: vec![(
                doc.path.clone(),
                vec![TextEdit {
                    range: Range::new(Position::new(0, 0), Position::new(0, 0)),
                    text: format!("Bundle-SymbolicName: {inferred}\n"),
                }],
            )],
            data: None,
        });
    }

    if !has_ver {
        let end = position(&doc.text, doc.text.len());
        let prefix = if doc.text.is_empty() || doc.text.ends_with('\n') { "" } else { "\n" };
        actions.push(CodeAction {
            title: "Add `Bundle-Version: 1.0.0`".into(),
            kind: Some("quickfix".into()),
            preferred: !has_bsn,
            edits: vec![(
                doc.path.clone(),
                vec![TextEdit { range: Range::new(end, end), text: format!("{prefix}Bundle-Version: 1.0.0\n") }],
            )],
            data: None,
        });
    }

    actions
}

fn infer_symbolic_name(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let folder = norm
        .rsplit_once('/')
        .and_then(|(dir, _)| dir.rsplit('/').next())
        .unwrap_or("my.module");
    format!("com.acme.{}", folder.replace('-', "."))
}

pub fn is_valid_osgi_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return false;
    }
    let numeric_count = parts.len().min(3);
    for p in &parts[..numeric_count] {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    if parts.len() == 4 {
        let q = parts[3];
        if q.is_empty() || !q.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return false;
        }
    }
    true
}
