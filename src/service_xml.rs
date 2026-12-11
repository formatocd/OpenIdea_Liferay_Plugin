//! Liferay `service.xml` and Liferay XML descriptors (`portlet.xml`,
//! `liferay-portlet.xml`, `liferay-display.xml`) support:
//! - Entity / column / finder parser
//! - Diagnostics (missing `package-path`, entity without primary key, duplicate entities/columns,
//!   finder referencing undefined column)
//! - Go to Definition & Gutter Line Markers between `service.xml` `<entity name="...">` and
//!   `*LocalServiceImpl.java` / `*ServiceImpl.java`
//! - Completion and Hover documentation for Service Builder elements and column types

use openidea_plugin::hover::Hover;
use openidea_plugin::providers::{CompletionItem, CompletionKind, Document, LineMarker};
use openidea_plugin::text::{offset, position};
use openidea_plugin::{Diagnostic, Location, Position, Range, Severity, host};
use std::collections::BTreeSet;

pub const COLUMN_TYPES: &[&str] = &[
    "String",
    "long",
    "int",
    "boolean",
    "Date",
    "double",
    "short",
    "float",
    "Blob",
    "Map",
    "Collection",
    "BigDecimal",
];

pub const SERVICE_XML_TAG_DOCS: &[(&str, &str)] = &[
    (
        "service-builder",
        "Root element of Liferay Service Builder. Declares `package-path` and optional `dependency-injector=\"ds\"`.",
    ),
    (
        "namespace",
        "Short prefix (e.g. `ACME`) prepended to generated database table names (`ACME_EntityName`).",
    ),
    (
        "entity",
        "Defines a persistent Liferay model entity and its generated Local/Remote services (`local-service`, `remote-service`, `uuid`).",
    ),
    (
        "column",
        "Defines a database column and Java model property (`name`, `type`, `primary`, `db-name`, `localized`).",
    ),
    (
        "order",
        "Default sorting order for generated finder queries (`by=\"asc\" | \"desc\"`).",
    ),
    (
        "order-column",
        "Column used inside `<order>` (`name`, `order-by`, `case-sensitive`).",
    ),
    (
        "finder",
        "Generates custom finder methods (`findBy...`, `fetchBy...`, `countBy...`) on the Persistence class.",
    ),
    (
        "finder-column",
        "Column referenced by a `<finder>` (`name`, `comparator`, `arrayable-operator`).",
    ),
    (
        "reference",
        "Injects another Liferay entity's service (Spring-style; with `dependency-injector=\"ds\"`, prefer `@Reference`).",
    ),
    (
        "exceptions",
        "Declares custom `<exception>` classes generated in the API module.",
    ),
];

#[derive(Clone, Debug)]
pub struct XmlAttrVal {
    pub value: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub struct ServiceColumn {
    pub name: XmlAttrVal,
    pub col_type: Option<XmlAttrVal>,
    pub primary: bool,
}

#[derive(Clone, Debug)]
pub struct ServiceFinderCol {
    pub name: XmlAttrVal,
}

#[derive(Clone, Debug)]
pub struct ServiceFinder {
    pub name: XmlAttrVal,
    pub columns: Vec<ServiceFinderCol>,
}

#[derive(Clone, Debug)]
pub struct ServiceEntity {
    pub name: XmlAttrVal,
    pub local_service: bool,
    pub remote_service: bool,
    pub columns: Vec<ServiceColumn>,
    pub finders: Vec<ServiceFinder>,
}

#[derive(Clone, Debug, Default)]
pub struct ServiceXml {
    pub package_path: Option<XmlAttrVal>,
    pub entities: Vec<ServiceEntity>,
}

pub fn is_service_xml(path: &str) -> bool {
    let norm = path.replace('\\', "/");
    norm.ends_with("/service.xml") || norm == "service.xml"
}

fn find_attr(tag: &str, tag_offset: usize, attr: &str) -> Option<XmlAttrVal> {
    let pat = format!("{attr}=\"");
    let idx = tag.find(&pat)? + pat.len();
    let end = tag[idx..].find('"')? + idx;
    Some(XmlAttrVal {
        value: tag[idx..end].to_owned(),
        start: tag_offset + idx,
        end: tag_offset + end,
    })
}

pub fn parse_service_xml(text: &str) -> ServiceXml {
    let mut out = ServiceXml::default();
    let mut current_entity: Option<ServiceEntity> = None;
    let mut current_finder: Option<ServiceFinder> = None;
    let mut at = 0;

    while let Some(rel) = text[at..].find('<') {
        let lt = at + rel;
        let rest = &text[lt + 1..];
        // Skip comments and processing instructions
        if rest.starts_with("!--") {
            at = text[lt + 4..].find("-->").map_or(text.len(), |i| lt + 4 + i + 3);
            continue;
        }
        if rest.starts_with('?') || rest.starts_with('!') {
            at = text[lt + 1..].find('>').map_or(text.len(), |i| lt + 2 + i);
            continue;
        }

        let Some(gt_rel) = rest.find('>') else { break };
        let tag_body = &rest[..gt_rel];
        let tag_offset = lt + 1;
        at = lt + 1 + gt_rel + 1;

        let trimmed = tag_body.trim();
        if let Some(closing) = trimmed.strip_prefix('/') {
            let name = closing.trim();
            if name == "finder" {
                if let (Some(ent), Some(f)) = (current_entity.as_mut(), current_finder.take()) {
                    ent.finders.push(f);
                }
            } else if name == "entity" {
                if let Some(mut ent) = current_entity.take() {
                    if let Some(f) = current_finder.take() {
                        ent.finders.push(f);
                    }
                    out.entities.push(ent);
                }
            }
            continue;
        }

        let self_closing = trimmed.ends_with('/');
        let tag_name: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();

        match tag_name.as_str() {
            "service-builder" => {
                out.package_path = find_attr(tag_body, tag_offset, "package-path");
            }
            "entity" => {
                if let Some(prev) = current_entity.take() {
                    out.entities.push(prev);
                }
                if let Some(name) = find_attr(tag_body, tag_offset, "name") {
                    let local = find_attr(tag_body, tag_offset, "local-service")
                        .is_none_or(|v| v.value != "false");
                    let remote = find_attr(tag_body, tag_offset, "remote-service")
                        .is_some_and(|v| v.value == "true");
                    let ent = ServiceEntity {
                        name,
                        local_service: local,
                        remote_service: remote,
                        columns: Vec::new(),
                        finders: Vec::new(),
                    };
                    if self_closing {
                        out.entities.push(ent);
                    } else {
                        current_entity = Some(ent);
                    }
                }
            }
            "column" => {
                if let Some(ent) = current_entity.as_mut() {
                    if let Some(name) = find_attr(tag_body, tag_offset, "name") {
                        let col_type = find_attr(tag_body, tag_offset, "type");
                        let primary = find_attr(tag_body, tag_offset, "primary")
                            .is_some_and(|v| v.value == "true");
                        ent.columns.push(ServiceColumn { name, col_type, primary });
                    }
                }
            }
            "finder" => {
                if let Some(name) = find_attr(tag_body, tag_offset, "name") {
                    let finder = ServiceFinder { name, columns: Vec::new() };
                    if self_closing {
                        if let Some(ent) = current_entity.as_mut() {
                            ent.finders.push(finder);
                        }
                    } else {
                        current_finder = Some(finder);
                    }
                }
            }
            "finder-column" => {
                if let Some(f) = current_finder.as_mut() {
                    if let Some(name) = find_attr(tag_body, tag_offset, "name") {
                        f.columns.push(ServiceFinderCol { name });
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(mut ent) = current_entity.take() {
        if let Some(f) = current_finder.take() {
            ent.finders.push(f);
        }
        out.entities.push(ent);
    }

    out
}

/// Live diagnostics for `service.xml`.
pub fn diagnostics(doc: &Document) -> Vec<Diagnostic> {
    if !is_service_xml(&doc.path) {
        return Vec::new();
    }

    let parsed = parse_service_xml(&doc.text);
    let mut diags = Vec::new();

    if parsed.package_path.as_ref().is_none_or(|p| p.value.trim().is_empty()) {
        let mut d = Diagnostic::new(
            Range::new(Position::new(0, 0), Position::new(0, 0)),
            Severity::Error,
            "Missing `package-path` attribute on `<service-builder>`",
        )
        .code("service-xml.missing-package-path");
        d.source = Some("liferay".into());
        diags.push(d);
    }

    let mut entity_names = BTreeSet::new();
    for ent in &parsed.entities {
        let ent_range = Range::new(position(&doc.text, ent.name.start), position(&doc.text, ent.name.end));
        if !entity_names.insert(ent.name.value.clone()) {
            let mut d = Diagnostic::new(
                ent_range,
                Severity::Error,
                format!("Duplicate Service Builder entity `{}`", ent.name.value),
            )
            .code("service-xml.duplicate-entity");
            d.source = Some("liferay".into());
            diags.push(d);
        }

        let mut col_names = BTreeSet::new();
        let mut has_primary = false;
        for col in &ent.columns {
            let col_range = Range::new(position(&doc.text, col.name.start), position(&doc.text, col.name.end));
            if col.primary {
                has_primary = true;
            }
            if !col_names.insert(col.name.value.clone()) {
                let mut d = Diagnostic::new(
                    col_range,
                    Severity::Error,
                    format!("Duplicate column `{}` in entity `{}`", col.name.value, ent.name.value),
                )
                .code("service-xml.duplicate-column");
                d.source = Some("liferay".into());
                diags.push(d);
            }
            if let Some(ref ct) = col.col_type {
                if !COLUMN_TYPES.contains(&ct.value.as_str()) {
                    let tr = Range::new(position(&doc.text, ct.start), position(&doc.text, ct.end));
                    let mut d = Diagnostic::new(
                        tr,
                        Severity::Warning,
                        format!("Unrecognized Service Builder column type `{}`", ct.value),
                    )
                    .code("service-xml.unknown-column-type");
                    d.source = Some("liferay".into());
                    diags.push(d);
                }
            }
        }

        if !ent.columns.is_empty() && !has_primary {
            let mut d = Diagnostic::new(
                ent_range,
                Severity::Error,
                format!("Entity `{}` has columns but no `primary=\"true\"` column", ent.name.value),
            )
            .code("service-xml.missing-primary-key");
            d.source = Some("liferay".into());
            diags.push(d);
        }

        for finder in &ent.finders {
            for fcol in &finder.columns {
                if !col_names.contains(&fcol.name.value) && fcol.name.value != "uuid" {
                    let r = Range::new(position(&doc.text, fcol.name.start), position(&doc.text, fcol.name.end));
                    let mut d = Diagnostic::new(
                        r,
                        Severity::Error,
                        format!(
                            "Finder `{}` references unknown column `{}` on entity `{}`",
                            finder.name.value, fcol.name.value, ent.name.value
                        ),
                    )
                    .code("service-xml.unknown-finder-column");
                    d.source = Some("liferay".into());
                    diags.push(d);
                }
            }
        }
    }

    diags
}

/// Completion inside `service.xml` (column types, finder columns, and Service Builder tags).
pub fn completion(doc: &Document, at: Position) -> Vec<CompletionItem> {
    if !is_service_xml(&doc.path) {
        return Vec::new();
    }
    let Some(off) = offset(&doc.text, at) else {
        return Vec::new();
    };
    let line_start = doc.text[..off].rfind('\n').map_or(0, |i| i + 1);
    let before = &doc.text[line_start..off];

    // Inside `type="..."` on `<column`
    if before.contains("<column") && before.ends_with("type=\"") {
        return COLUMN_TYPES
            .iter()
            .map(|t| CompletionItem::new(t, CompletionKind::TypeParameter))
            .collect();
    }

    // Inside `<finder-column name="` -> suggest columns of the document
    if before.contains("<finder-column") && before.ends_with("name=\"") {
        let parsed = parse_service_xml(&doc.text);
        let mut seen = BTreeSet::new();
        let mut items = Vec::new();
        for ent in &parsed.entities {
            for col in &ent.columns {
                if seen.insert(col.name.value.clone()) {
                    items.push(CompletionItem::new(&col.name.value, CompletionKind::Field));
                }
            }
        }
        return items;
    }

    // Tag completion after `<`
    if before.trim_end().ends_with('<') {
        return SERVICE_XML_TAG_DOCS
            .iter()
            .map(|(tag, desc)| {
                let mut item = CompletionItem::new(tag, CompletionKind::Keyword);
                item.documentation = Some((*desc).to_owned());
                item
            })
            .collect();
    }

    Vec::new()
}

/// Hover documentation for `service.xml` tags.
pub fn hover(doc: &Document, at: Position) -> Option<Hover> {
    if !is_service_xml(&doc.path) {
        return None;
    }
    let off = offset(&doc.text, at)?;
    let bytes = doc.text.as_bytes();
    let mut start = off;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'-') {
        start -= 1;
    }
    let mut end = off;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-') {
        end += 1;
    }
    let word = &doc.text[start..end];
    SERVICE_XML_TAG_DOCS
        .iter()
        .find(|(tag, _)| *tag == word)
        .map(|(tag, desc)| {
            let range = Range::new(position(&doc.text, start), position(&doc.text, end));
            Hover::new(format!("**`<{tag}>`** (Liferay Service Builder)\n\n{desc}")).range(range)
        })
}

/// Go to Definition from `service.xml` `<entity name="Foo">` -> `FooLocalServiceImpl.java` / `FooServiceImpl.java`,
/// and from `*LocalServiceImpl.java` / `*ServiceImpl.java` -> `<entity name="...">` in `service.xml`.
pub fn definition(doc: &Document, at: Position) -> Vec<Location> {
    let Some(project) = host::project_of(&doc.path) else {
        return Vec::new();
    };
    let Some(off) = offset(&doc.text, at) else {
        return Vec::new();
    };

    if is_service_xml(&doc.path) {
        let parsed = parse_service_xml(&doc.text);
        for ent in &parsed.entities {
            if off >= ent.name.start && off <= ent.name.end {
                return find_entity_java_targets(&project, &ent.name.value);
            }
        }
    } else if doc.language == "java" {
        if let Some(entity_name) = extract_service_impl_entity(&doc.path) {
            return find_entity_in_service_xml(&project, &entity_name);
        }
    }

    Vec::new()
}

/// Gutter line markers on `service.xml` `<entity>` lines and on `*LocalServiceImpl.java` class declarations.
pub fn line_markers(doc: &Document) -> Vec<LineMarker> {
    let Some(project) = host::project_of(&doc.path) else {
        return Vec::new();
    };

    if is_service_xml(&doc.path) {
        let parsed = parse_service_xml(&doc.text);
        let mut markers = Vec::new();
        for ent in &parsed.entities {
            let targets = find_entity_java_targets(&project, &ent.name.value);
            if let Some(first) = targets.into_iter().next() {
                let line = position(&doc.text, ent.name.start).line;
                markers.push(LineMarker {
                    line,
                    icon: Some("navigate".into()),
                    tooltip: format!("Go to {}LocalServiceImpl / ServiceImpl", ent.name.value),
                    target: Some(first),
                });
            }
        }
        return markers;
    }

    if doc.language == "java" {
        if let Some(entity_name) = extract_service_impl_entity(&doc.path) {
            if let Some(target) = find_entity_in_service_xml(&project, &entity_name).into_iter().next() {
                let class_line = doc
                    .text
                    .lines()
                    .enumerate()
                    .find_map(|(i, l)| l.contains("class ").then_some(i as u32))
                    .unwrap_or(0);
                return vec![LineMarker {
                    line: class_line,
                    icon: Some("navigate".into()),
                    tooltip: format!("Go to <entity name=\"{entity_name}\"> in service.xml"),
                    target: Some(target),
                }];
            }
        }
    }

    Vec::new()
}

fn extract_service_impl_entity(path: &str) -> Option<String> {
    let file = path.replace('\\', "/");
    let name = file.rsplit('/').next()?;
    if let Some(e) = name.strip_suffix("LocalServiceImpl.java") {
        return (!e.is_empty()).then(|| e.to_owned());
    }
    if let Some(e) = name.strip_suffix("ServiceImpl.java") {
        return (!e.is_empty()).then(|| e.to_owned());
    }
    None
}

fn find_entity_java_targets(project: &openidea_plugin::Project, entity: &str) -> Vec<Location> {
    let mut locs = Vec::new();
    for suffix in ["LocalServiceImpl.java", "ServiceImpl.java"] {
        let glob = format!("**/{entity}{suffix}");
        if let Ok(paths) = project.find_files(&glob, 4) {
            for p in paths {
                locs.push(Location { path: p, range: Range::new(Position::new(0, 0), Position::new(0, 0)) });
            }
        }
    }
    locs
}

fn find_entity_in_service_xml(project: &openidea_plugin::Project, entity: &str) -> Vec<Location> {
    let Ok(files) = project.find_files("**/service.xml", 16) else {
        return Vec::new();
    };
    let mut locs = Vec::new();
    for path in files {
        if let Ok(text) = project.read_file(&path) {
            let parsed = parse_service_xml(&text);
            for ent in parsed.entities {
                if ent.name.value == entity {
                    let range = Range::new(position(&text, ent.name.start), position(&text, ent.name.end));
                    locs.push(Location { path: path.clone(), range });
                }
            }
        }
    }
    locs
}
