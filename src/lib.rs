//! Liferay DXP / Portal plugin for OpenIDEA.
//!
//! Combines:
//! - Liferay Workspace & Gradle/Blade CLI tasks + Tomcat/WildFly Server Run Configurations
//! - `bnd.bnd` custom language (highlighting, outline, folding, completion, hover, diagnostics, quick fixes)
//! - `service.xml` diagnostics, completion, hover, Go to Definition & Gutter Line Markers
//! - OSGi `.config` custom language (highlighting, outline, completion, hover, diagnostics)
//! - `Language.properties` & `gradle.properties` diagnostics, hover, completion & Java `LanguageUtil` navigation
//! - Liferay Workspace Tool Window (`liferay-workspace`) and `RunAnything` (`blade` / `liferay`)

pub mod bnd;
pub mod language_props;
pub mod osgi_config;
pub mod releases;
pub mod server;
pub mod service_xml;
pub mod view;
pub mod workspace;

use openidea_plugin::diagnostics::DiagnosticsProvider;
use openidea_plugin::hover::{Hover, HoverProvider};
use openidea_plugin::providers::{CodeAction, CompletionItem, Document, LineMarker, Providers};
use openidea_plugin::syntax::{Fold, Symbol, SyntaxProvider, Token};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    Context, Diagnostic, Error, Event, EventKind, ExecutionConfigurations, Invocation, Location, Plugin,
    PluginExecutionConfiguration, Position, Range, RunAnything, RunAnythingItem, host, register_plugin,
};

#[derive(Default)]
pub struct LiferayPlugin;

impl Plugin for LiferayPlugin {
    fn activate(&mut self, ctx: &Context) -> Result<(), Error> {
        if ctx.has("events") {
            let _ = host::subscribe(EventKind::FileSaved);
            let _ = host::subscribe(EventKind::FilesChanged);
        }
        Ok(())
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "workspace.new" => server::new_workspace_wizard(),
            "workspace.refresh" => {
                host::refresh_view(view::VIEW_ID);
                Ok(Some("Liferay Workspace refreshed".into()))
            }
            "workspace.init-bundle" => server::run_workspace_task(ctx, "initBundle", None),
            "workspace.deploy" => server::run_workspace_task(ctx, "deploy", arg),
            "workspace.watch" => server::run_workspace_task(ctx, "watch", arg),
            "workspace.build-service" => server::run_workspace_task(ctx, "buildService", arg),
            "workspace.create-module" => server::create_module_wizard(ctx),
            "server.start" => server::control_server(ctx, "start"),
            "server.debug" => server::control_server(ctx, "debug"),
            "server.stop" => server::control_server(ctx, "stop"),
            "server.logs" => server::tail_server_logs(ctx),
            _ => Err(Error::NotFound(format!("unknown Liferay command: {id}"))),
        }
    }

    fn handle_events(&mut self, events: &[Event], _ctx: &Invocation) {
        let mut should_refresh = false;
        for event in events {
            if let Some(term) = event.terminal_exited() {
                if term.key.starts_with("liferay-") {
                    should_refresh = true;
                }
            } else if event.run_exited().is_some() {
                should_refresh = true;
            } else if let Event::FileSaved(path) = event {
                let norm = path.replace('\\', "/");
                if norm.ends_with("/bnd.bnd")
                    || norm.ends_with("/service.xml")
                    || norm.ends_with("/gradle.properties")
                {
                    should_refresh = true;
                }
            } else if let Event::FilesChanged(batch) = event {
                if batch
                    .created
                    .iter()
                    .chain(&batch.modified)
                    .chain(&batch.removed)
                    .any(|p| {
                        let norm = p.replace('\\', "/");
                        norm.ends_with("/bnd.bnd")
                            || norm.ends_with("/service.xml")
                            || norm.ends_with("/gradle.properties")
                            || norm.contains("/bundles/")
                    })
                {
                    should_refresh = true;
                }
            }
        }
        if should_refresh {
            host::refresh_view(view::VIEW_ID);
        }
    }
}

impl SyntaxProvider for LiferayPlugin {
    fn highlights(&mut self, language: &str, text: &str) -> Vec<Token> {
        match language {
            "bnd" => bnd::highlights(text),
            "osgi-config" => osgi_config::highlights(text),
            _ => Vec::new(),
        }
    }

    fn outline(&mut self, language: &str, text: &str) -> Vec<Symbol> {
        match language {
            "bnd" => bnd::outline(text),
            "osgi-config" => osgi_config::outline(text),
            _ => Vec::new(),
        }
    }

    fn folding(&mut self, language: &str, text: &str) -> Vec<Fold> {
        match language {
            "bnd" => bnd::folding(text),
            _ => Vec::new(),
        }
    }
}

impl Providers for LiferayPlugin {
    fn completion(&mut self, doc: &Document, at: Position, _trigger: Option<&str>) -> Vec<CompletionItem> {
        match doc.language.as_str() {
            "bnd" => bnd::completion(doc, at),
            "osgi-config" => osgi_config::completion(doc, at),
            "xml" => service_xml::completion(doc, at),
            "properties" => language_props::completion_properties(doc, at),
            "java" => language_props::completion_in_java(doc, at),
            _ => Vec::new(),
        }
    }

    fn code_actions(&mut self, doc: &Document, _selection: Range) -> Vec<CodeAction> {
        match doc.language.as_str() {
            "bnd" => bnd::code_actions(doc),
            _ => Vec::new(),
        }
    }

    fn definition(&mut self, doc: &Document, at: Position) -> Vec<Location> {
        match doc.language.as_str() {
            "xml" => service_xml::definition(doc, at),
            "java" => {
                let mut locs = service_xml::definition(doc, at);
                locs.extend(language_props::definition_in_java(doc, at));
                locs
            }
            _ => Vec::new(),
        }
    }

    fn line_markers(&mut self, doc: &Document) -> Vec<LineMarker> {
        match doc.language.as_str() {
            "xml" | "java" => service_xml::line_markers(doc),
            _ => Vec::new(),
        }
    }
}

impl DiagnosticsProvider for LiferayPlugin {
    fn diagnostics(&mut self, doc: &Document) -> Vec<Diagnostic> {
        if host::setting_bool("enableDiagnostics") == Some(false) {
            return Vec::new();
        }
        match doc.language.as_str() {
            "bnd" => bnd::diagnostics(doc),
            "osgi-config" => osgi_config::diagnostics(doc),
            "xml" => service_xml::diagnostics(doc),
            "properties" => language_props::diagnostics(doc),
            _ => Vec::new(),
        }
    }
}

impl HoverProvider for LiferayPlugin {
    fn hover(&mut self, doc: &Document, at: Position) -> Option<Hover> {
        match doc.language.as_str() {
            "bnd" => bnd::hover(doc, at),
            "osgi-config" => osgi_config::hover(doc, at),
            "xml" => service_xml::hover(doc, at),
            "properties" => language_props::hover_properties(doc, at),
            "java" => language_props::hover_in_java(doc, at),
            _ => None,
        }
    }
}

impl Views for LiferayPlugin {
    fn render(&mut self, id: &str, _viewport: Option<Viewport>, ctx: &Invocation) -> Result<View, Error> {
        match id {
            view::VIEW_ID => view::render(ctx),
            _ => Err(Error::NotFound(format!("unknown view: {id}"))),
        }
    }

    fn handle(&mut self, id: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        match id {
            view::VIEW_ID => view::handle(event, ctx),
            _ => Err(Error::NotFound(format!("unknown view: {id}"))),
        }
    }
}

impl ExecutionConfigurations for LiferayPlugin {
    fn execution_configurations(&mut self, project_root: &str) -> Vec<PluginExecutionConfiguration> {
        server::build_execution_configurations(project_root)
    }
}

impl RunAnything for LiferayPlugin {
    fn suggest(&mut self, _project: &str, prefix: &str, text: &str) -> Vec<RunAnythingItem> {
        server::suggest_run_anything(prefix, text)
    }

    fn run(&mut self, project: &str, prefix: &str, line: &str) -> bool {
        server::execute_run_anything(project, prefix, line)
    }
}

register_plugin!(
    LiferayPlugin,
    syntax,
    providers,
    diagnostics,
    hover,
    views,
    execution_configurations,
    run_anything,
);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    fn doc(path: &str, language: &str, text: &str) -> Document {
        Document { path: path.into(), language: language.into(), version: 1, text: text.into() }
    }

    #[test]
    fn bnd_highlighting_outline_and_diagnostics() {
        let text = "Bundle-Name: Sample\nBundle-SymbolicName: com.acme.sample\nBundle-Version: invalid!\n";
        let tokens = bnd::highlights(text);
        assert!(!tokens.is_empty());

        let outline = bnd::outline(text);
        assert_eq!(outline.len(), 3);
        assert_eq!(outline[0].name, "Bundle-Name");

        let d = doc("/ws/modules/sample/bnd.bnd", "bnd", text);
        let diags = bnd::diagnostics(&d);
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("bnd.invalid-version")));
    }

    #[test]
    fn bnd_missing_headers_produce_quick_fixes() {
        let d = doc("/ws/modules/todo-web/bnd.bnd", "bnd", "Bundle-Name: Todo Web\n");
        let diags = bnd::diagnostics(&d);
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("bnd.missing-symbolic-name")));
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("bnd.missing-version")));

        let actions = bnd::code_actions(&d);
        assert_eq!(actions.len(), 2);
        assert!(actions[0].title.contains("com.acme.todo.web"));
    }

    #[test]
    fn service_xml_diagnostics_detect_missing_pk_and_unknown_finder_col() {
        let xml = r#"<service-builder package-path="com.acme.todo">
            <namespace>ACME</namespace>
            <entity name="TodoItem" local-service="true">
                <column name="title" type="String" />
                <finder name="MissingCol" return-type="Collection">
                    <finder-column name="nonExistent" />
                </finder>
            </entity>
        </service-builder>"#;
        let d = doc("/ws/modules/todo-service/service.xml", "xml", xml);
        let diags = service_xml::diagnostics(&d);
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("service-xml.missing-primary-key")));
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("service-xml.unknown-finder-column")));
    }

    #[test]
    fn osgi_config_diagnostics_and_hover() {
        let text = "enabled=B\"true\"\nretries=I\"5\"\nbadPrefix=Z\"oops\"\n";
        let d = doc("/ws/configs/dev/com.acme.MyConfig.config", "osgi-config", text);
        let diags = osgi_config::diagnostics(&d);
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("osgi-config.unknown-type-prefix")));

        let h = osgi_config::hover(&d, Position::new(0, 8));
        assert!(h.is_some_and(|x| x.markdown.contains("Boolean")));
    }

    #[test]
    fn language_properties_diagnostics_catch_unescaped_quote() {
        let text = "hello=Don't forget {0}!\nok=Don''t forget {0}!\nhello=Duplicate\n";
        let d = doc("/ws/modules/web/src/main/resources/content/Language.properties", "properties", text);
        let diags = language_props::diagnostics(&d);
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("liferay.language.unescaped-quote")));
        assert!(diags.iter().any(|x| x.code.as_deref() == Some("liferay.language.duplicate-key")));
    }

    #[test]
    fn workspace_detection_and_run_anything_with_mock_host() {
        let host = MockHost::install();
        host.add_file("gradle.properties", "liferay.workspace.product=dxp-2024.q4.0\n");
        host.add_file("gradlew", "#!/bin/sh\n");
        host.add_file(
            "modules/todo-web/bnd.bnd",
            "Bundle-Name: Todo Web\nBundle-SymbolicName: com.acme.todo.web\nBundle-Version: 1.0.0\n",
        );
        host.add_file("bundles/tomcat-9.0.83/bin/catalina.sh", "#!/bin/sh\n");

        let mut plugin = LiferayPlugin;
        let configs = plugin.execution_configurations("/project");
        assert!(configs.iter().any(|c| c.launch.config.id == "liferay-deploy"));
        let debug_cfg = configs
            .iter()
            .find(|c| c.launch.config.id == "liferay-server-debug")
            .expect("expected liferay-server-debug configuration");
        assert!(
            debug_cfg.launch.env.iter().any(|(k, v)| k == "JPDA_ADDRESS" && v == "127.0.0.1:8000"),
            "Tomcat debug configuration must bind to loopback by default, got: {:?}",
            debug_cfg.launch.env
        );
        assert_eq!(server::jdwp_address(8000, false), "127.0.0.1:8000");
        assert_eq!(server::jdwp_address(8000, true), "*:8000");

        let suggestions = plugin.suggest("/project", "blade", "blade gw");
        assert!(suggestions.iter().any(|s| s.label == "blade gw deploy"));
    }

    #[test]
    fn blade_init_args_and_path_joining() {
        assert_eq!(server::join_path("/home/dev/projects/", "my-ws"), "/home/dev/projects/my-ws");
        assert_eq!(server::join_path(r"D:\Proyectos\", "my-ws"), r"D:\Proyectos\my-ws");

        let args = server::build_blade_init_args("/home/dev", "gradle", "dxp-2025.q1.0", "my-ws");
        assert_eq!(
            args,
            vec!["init", "--base", "/home/dev", "-b", "gradle", "-v", "dxp-2025.q1.0", "my-ws"]
        );
    }

    #[test]
    fn parses_official_releases_json_and_blade_list() {
        let json = r#"[
            {"releaseKey":"dxp-2025.q1.0","product":"dxp","productVersion":"DXP 2025.Q1.0","promoted":"true"},
            {"releaseKey":"portal-7.4-ga129","product":"portal","productVersion":"Portal 7.4 GA129","promoted":true},
            {"releaseKey":"dxp-7.3-u10","product":"dxp","productVersion":"DXP 7.3 U10","promoted":"false"}
        ]"#;
        let list = releases::parse_releases_json(json);
        assert_eq!(list.len(), 3);
        assert!(list[0].promoted);
        assert!(list[1].promoted);
        assert!(!list[2].promoted);

        let blade_out = "dxp-2025.q1.0\nportal-7.4-ga129\nSome header text\n";
        let from_blade = releases::parse_blade_list_output(blade_out);
        assert_eq!(from_blade.len(), 2);
        assert_eq!(from_blade[0].release_key, "dxp-2025.q1.0");
    }
}
