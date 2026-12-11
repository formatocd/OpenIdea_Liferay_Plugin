//! Liferay Workspace detection, `gradle.properties` parsing, module discovery
//! and bundle (Tomcat / WildFly) detection.

use openidea_plugin::Project;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildSystem {
    Gradle,
    Maven,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerType {
    Tomcat,
    WildFly,
    Unknown,
}

impl ServerType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tomcat => "Tomcat",
            Self::WildFly => "WildFly",
            Self::Unknown => "Liferay Bundle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    OsgiBundle,
    ServiceBuilder,
    Fragment,
    Theme,
    War,
}

impl ModuleKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::OsgiBundle => "OSGi",
            Self::ServiceBuilder => "Service Builder",
            Self::Fragment => "Fragment",
            Self::Theme => "Theme",
            Self::War => "WAR",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiferayModule {
    /// Display name (e.g. `my-portlet` or `modules:apps:my-portlet`).
    pub name: String,
    /// Project-relative directory path using `/` separators.
    pub rel_dir: String,
    /// Gradle task path prefix (e.g. `:modules:my-portlet`), if applicable.
    pub gradle_path: String,
    /// Primary descriptor file (`bnd.bnd` or `service.xml`).
    pub descriptor_path: String,
    pub kind: ModuleKind,
    pub has_service_xml: bool,
    pub symbolic_name: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub root: String,
    pub is_liferay_workspace: bool,
    pub build_system: BuildSystem,
    pub product: Option<String>,
    pub bundle_url: Option<String>,
    pub home_dir: String,
    pub modules_dir: String,
    pub has_gradlew: bool,
    pub has_bundle: bool,
    pub server_type: ServerType,
    pub server_dir: Option<String>,
    pub modules: Vec<LiferayModule>,
}

/// Parses `key=value` pairs from a Java `.properties` file (such as `gradle.properties`).
pub fn parse_properties(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=').or_else(|| line.split_once(':')) {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_owned(), v.trim().to_owned());
            }
        }
    }
    map
}

/// Normalizes a path to use `/` and strips leading `root/`.
pub fn to_relative(root: &str, path: &str) -> String {
    let norm_root = root.replace('\\', "/");
    let norm_root = norm_root.trim_end_matches('/');
    let norm_path = path.replace('\\', "/");
    if let Some(rest) = norm_path.strip_prefix(norm_root) {
        rest.trim_start_matches('/').to_owned()
    } else {
        norm_path.trim_start_matches('/').to_owned()
    }
}

/// Converts a project-relative module dir (`modules/apps/todo`) into a Gradle path (`:modules:apps:todo`).
pub fn to_gradle_path(rel_dir: &str) -> String {
    let clean = rel_dir.trim_matches('/');
    if clean.is_empty() {
        return String::new();
    }
    format!(":{}", clean.replace('/', ":"))
}

/// Inspects an OpenIDEA [`Project`] to detect Liferay Workspace structure,
/// modules (`bnd.bnd`, `service.xml`), and Tomcat/WildFly bundle home.
pub fn inspect_workspace(project: &Project) -> WorkspaceInfo {
    let root = project.root().unwrap_or_default();
    let gradle_props_text = project.read_file("gradle.properties").unwrap_or_default();
    let props = parse_properties(&gradle_props_text);

    let product = props.get("liferay.workspace.product").cloned();
    let bundle_url = props.get("liferay.workspace.bundle.url").cloned();
    let home_dir = props
        .get("liferay.workspace.home.dir")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "bundles".to_owned());
    let modules_dir = props
        .get("liferay.workspace.modules.dir")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "modules".to_owned());

    let settings_gradle = project.read_file("settings.gradle").unwrap_or_default();
    let has_pom = project.exists("pom.xml").unwrap_or(false);
    let has_gradlew = project.exists("gradlew").unwrap_or(false) || project.exists("gradlew.bat").unwrap_or(false);

    let build_system = if !settings_gradle.is_empty() || has_gradlew || !gradle_props_text.is_empty() {
        BuildSystem::Gradle
    } else if has_pom {
        BuildSystem::Maven
    } else {
        BuildSystem::Gradle
    };

    let bnd_files = project.find_files("**/bnd.bnd", 256).unwrap_or_default();
    let service_xml_files = project.find_files("**/service.xml", 128).unwrap_or_default();

    let is_liferay_workspace = product.is_some()
        || bundle_url.is_some()
        || settings_gradle.contains("com.liferay.gradle.plugins.workspace")
        || !bnd_files.is_empty()
        || !service_xml_files.is_empty();

    let mut service_dirs = std::collections::BTreeSet::new();
    for sxml in &service_xml_files {
        let rel = to_relative(&root, sxml);
        if let Some((dir, _)) = rel.rsplit_once('/') {
            service_dirs.insert(dir.to_owned());
        }
    }

    let mut modules = Vec::new();
    let mut seen_dirs = std::collections::BTreeSet::new();

    for bnd in &bnd_files {
        let rel_bnd = to_relative(&root, bnd);
        // Ignore build output directories
        if rel_bnd.contains("/build/") || rel_bnd.contains("/target/") || rel_bnd.starts_with("bundles/") {
            continue;
        }
        let rel_dir = rel_bnd.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
        if !seen_dirs.insert(rel_dir.clone()) {
            continue;
        }
        let content = project.read_file(&rel_bnd).unwrap_or_default();
        let headers = parse_bnd_headers_quick(&content);
        let has_service_xml = service_dirs.contains(&rel_dir);
        let kind = if headers.contains_key("Fragment-Host") {
            ModuleKind::Fragment
        } else if has_service_xml || headers.get("Liferay-Service").is_some_and(|v| v == "true") {
            ModuleKind::ServiceBuilder
        } else if rel_dir.starts_with("wars/") {
            ModuleKind::War
        } else if rel_dir.starts_with("themes/") {
            ModuleKind::Theme
        } else {
            ModuleKind::OsgiBundle
        };
        let name = rel_dir.rsplit('/').next().unwrap_or(&rel_dir).to_owned();
        modules.push(LiferayModule {
            name: if name.is_empty() { "root".to_owned() } else { name },
            gradle_path: to_gradle_path(&rel_dir),
            rel_dir,
            descriptor_path: rel_bnd,
            kind,
            has_service_xml,
            symbolic_name: headers.get("Bundle-SymbolicName").cloned(),
            version: headers.get("Bundle-Version").cloned(),
        });
    }

    modules.sort_by(|a, b| a.rel_dir.cmp(&b.rel_dir));

    // Detect bundle / Tomcat / WildFly
    let (has_bundle, server_type, server_dir) = detect_bundle(project, &root, &home_dir);

    WorkspaceInfo {
        root,
        is_liferay_workspace,
        build_system,
        product,
        bundle_url,
        home_dir,
        modules_dir,
        has_gradlew,
        has_bundle,
        server_type,
        server_dir,
        modules,
    }
}

fn detect_bundle(project: &Project, root: &str, home_dir: &str) -> (bool, ServerType, Option<String>) {
    let base = home_dir.trim_end_matches('/');
    let base_prefix = format!("{base}/");

    let catalina_matches = project.find_files("**/catalina.sh", 8).unwrap_or_default();
    if let Some(first) = catalina_matches
        .iter()
        .map(|p| to_relative(root, p))
        .find(|rel| rel.starts_with(&base_prefix))
        .or_else(|| catalina_matches.first().map(|p| to_relative(root, p)))
    {
        let dir = first.strip_suffix("/bin/catalina.sh").map(str::to_owned);
        return (true, ServerType::Tomcat, dir);
    }

    let wildfly_matches = project.find_files("**/standalone.sh", 8).unwrap_or_default();
    if let Some(first) = wildfly_matches
        .iter()
        .map(|p| to_relative(root, p))
        .find(|rel| rel.starts_with(&base_prefix))
        .or_else(|| wildfly_matches.first().map(|p| to_relative(root, p)))
    {
        let dir = first.strip_suffix("/bin/standalone.sh").map(str::to_owned);
        return (true, ServerType::WildFly, dir);
    }

    if project.exists(base).unwrap_or(false) {
        return (true, ServerType::Unknown, Some(base.to_owned()));
    }

    (false, ServerType::Unknown, None)
}

fn parse_bnd_headers_quick(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            if !key.is_empty() && !key.contains(' ') {
                map.insert(key.to_owned(), v.trim().to_owned());
            }
        }
    }
    map
}
