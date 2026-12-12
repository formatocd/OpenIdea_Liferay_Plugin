//! Liferay Workspace Tool Window (`liferay-workspace` view).

use crate::server;
use crate::workspace::inspect_workspace;
use openidea_plugin::views::{Body, Button, TreeItem, View, ViewEvent};
use openidea_plugin::{Error, Invocation, host};

pub const VIEW_ID: &str = "liferay-workspace";

/// Renders the Liferay Workspace tree view (Workspace metadata, Server actions, and Modules).
pub fn render(ctx: &Invocation) -> Result<View, Error> {
    let Some(project) = ctx.project() else {
        return Ok(View::new(Body::Tree(vec![
            TreeItem::new("action:new-workspace", "New Liferay Workspace…")
                .detail("Create a new Gradle or Maven Liferay Workspace")
                .icon("add"),
        ]))
        .button(Button::new("new-workspace", "New Workspace").icon("add"))
        .status("No project open"));
    };

    let ws = inspect_workspace(&project);
    if !ws.is_liferay_workspace {
        return Ok(View::new(Body::Tree(vec![
            TreeItem::new("action:new-workspace", "New Liferay Workspace…")
                .detail("Create a new Gradle or Maven Liferay Workspace (Blade CLI)")
                .icon("add"),
        ]))
        .button(Button::new("new-workspace", "New Workspace").icon("add"))
        .button(Button::new("refresh", "Refresh").icon("refresh"))
        .status("No Liferay Workspace detected in this project"));
    }

    let mut items = Vec::new();

    // 1. Workspace section
    let product_label = ws.product.as_deref().unwrap_or("Custom Workspace");
    items.push(
        TreeItem::new("section:workspace", "Workspace")
            .detail(product_label)
            .expandable(true),
    );
    items.push(
        TreeItem::new("action:new-workspace", "New Liferay Workspace…")
            .parent("section:workspace")
            .detail("Create a new workspace project")
            .icon("add"),
    );
    items.push(
        TreeItem::new("action:init-bundle", "Init Bundle")
            .parent("section:workspace")
            .detail("Download/extract Liferay bundle")
            .icon("download"),
    );
    items.push(
        TreeItem::new("action:deploy-all", "Deploy All Modules")
            .parent("section:workspace")
            .detail("gw deploy")
            .icon("run"),
    );
    items.push(
        TreeItem::new("action:watch", "Watch Modules")
            .parent("section:workspace")
            .detail("gw watch (hot deploy)")
            .icon("refresh"),
    );
    items.push(
        TreeItem::new("action:create-module", "Create Module…")
            .parent("section:workspace")
            .detail("Blade CLI wizard")
            .icon("add"),
    );

    // 2. Server section
    let server_detail = if ws.has_bundle {
        ws.server_dir.as_deref().unwrap_or(&ws.home_dir)
    } else {
        "Not initialized (run Init Bundle)"
    };
    items.push(
        TreeItem::new("server:default", ws.server_type.label())
            .detail(server_detail)
            .expandable(true),
    );
    items.push(
        TreeItem::new("server:start", "Start Server")
            .parent("server:default")
            .icon("run"),
    );
    items.push(
        TreeItem::new("server:debug", "Debug Server (JDWP)")
            .parent("server:default")
            .icon("debug"),
    );
    items.push(
        TreeItem::new("server:stop", "Stop Server")
            .parent("server:default")
            .icon("stop"),
    );
    items.push(
        TreeItem::new("server:logs", "Tail Server Logs")
            .parent("server:default")
            .icon("file"),
    );

    // 3. Modules section
    items.push(
        TreeItem::new("section:modules", "Modules")
            .detail(&format!("{} detected", ws.modules.len()))
            .expandable(true),
    );
    if ws.modules.is_empty() {
        items.push(
            TreeItem::new("action:create-module-empty", "No modules yet — Create Module…")
                .parent("section:modules")
                .detail("Double-click to run Blade CLI wizard")
                .icon("add"),
        );
    } else {
        for m in &ws.modules {
            let mut detail_parts = vec![m.kind.label().to_owned()];
            if let Some(ref ver) = m.version {
                detail_parts.push(format!("v{ver}"));
            }
            items.push(
                TreeItem::new(&format!("module:{}", m.rel_dir), &m.name)
                    .parent("section:modules")
                    .detail(&detail_parts.join(" · "))
                    .icon("module"),
            );
        }
    }

    let status = format!("{} · {} module(s)", product_label, ws.modules.len());
    Ok(View::new(Body::Tree(items))
        .button(Button::new("refresh", "Refresh").icon("refresh"))
        .button(Button::new("deploy", "Deploy").icon("run"))
        .button(Button::new("create", "New Module").icon("add"))
        .status(&status))
}

/// Handles clicks, toolbar buttons, and double-click activations in the Liferay tool window.
pub fn handle(event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
    match event {
        ViewEvent::Button(id) => match id.as_str() {
            "new-workspace" => {
                server::new_workspace_wizard()?;
                Ok(())
            }
            "refresh" => {
                host::refresh_view(VIEW_ID);
                Ok(())
            }
            "deploy" => {
                server::run_workspace_task(ctx, "deploy", None)?;
                Ok(())
            }
            "create" => {
                server::create_module_wizard(ctx)?;
                Ok(())
            }
            _ => Ok(()),
        },
        ViewEvent::Activate(key) => match key.as_str() {
            "action:new-workspace" => {
                server::new_workspace_wizard()?;
                Ok(())
            }
            "action:init-bundle" => {
                server::run_workspace_task(ctx, "initBundle", None)?;
                Ok(())
            }
            "action:deploy-all" => {
                server::run_workspace_task(ctx, "deploy", None)?;
                Ok(())
            }
            "action:watch" => {
                server::run_workspace_task(ctx, "watch", None)?;
                Ok(())
            }
            "action:create-module" | "action:create-module-empty" => {
                server::create_module_wizard(ctx)?;
                Ok(())
            }
            "server:start" => {
                server::control_server(ctx, "start")?;
                Ok(())
            }
            "server:debug" => {
                server::control_server(ctx, "debug")?;
                Ok(())
            }
            "server:stop" => {
                server::control_server(ctx, "stop")?;
                Ok(())
            }
            "server:logs" => {
                server::tail_server_logs(ctx)?;
                Ok(())
            }
            k if k.starts_with("module:") => {
                let rel_dir = k.trim_start_matches("module:");
                if let Some(project) = ctx.project() {
                    let root = project.root()?;
                    let bnd = format!("{}/{}/bnd.bnd", root.trim_end_matches(['/', '\\']), rel_dir);
                    host::open_location(&bnd, 0, 0)?;
                }
                Ok(())
            }
            _ => Ok(()),
        },
        _ => Ok(()),
    }
}
