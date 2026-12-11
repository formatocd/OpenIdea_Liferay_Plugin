//! Liferay Gradle/Blade tasks, Tomcat/WildFly Server control,
//! `ExecutionConfigurations`, and `RunAnything` (`blade ...` / `liferay ...`).

use crate::workspace::{ServerType, WorkspaceInfo, inspect_workspace, to_gradle_path, to_relative};
use openidea_plugin::details::ProcessLog;
use openidea_plugin::host::Command;
use openidea_plugin::{
    Error, Invocation, NotificationLevel, OutputMode, PickItem, PluginExecutionConfiguration,
    PluginLaunchConfiguration, PluginRunConfiguration, Project, RunAnythingItem, host,
};

/// Blade CLI module templates offered in `Liferay: Create Module`.
pub const BLADE_TEMPLATES: &[(&str, &str)] = &[
    ("mvc-portlet", "MVC Portlet (JSP + OSGi @Component)"),
    ("service-builder", "Service Builder (API + Service modules)"),
    ("api", "OSGi API module"),
    ("service", "OSGi Service implementation"),
    ("service-wrapper", "Liferay Service Wrapper"),
    ("panel-app", "Control Panel / Site Admin Panel App"),
    ("rest", "JAX-RS REST Endpoint"),
    ("rest-builder", "Headless REST Builder (OpenAPI)"),
    ("fragment", "JSP Host Fragment module"),
    ("portlet-configuration-icon", "Portlet Configuration Icon"),
    ("activator", "OSGi Bundle Activator"),
    ("theme", "Liferay Theme"),
    ("form-field", "DDM Form Field"),
];

/// Resolves the preferred build runner program and initial args (`blade gw ...`, `./gradlew ...`, or `gradle ...`).
pub fn resolve_build_runner(ws: &WorkspaceInfo) -> (String, Vec<String>) {
    let pref = host::setting_string("buildTool").unwrap_or_else(|| "auto".to_owned());
    match pref.as_str() {
        "blade" => ("blade".to_owned(), vec!["gw".to_owned()]),
        "gradlew" => ("gradlew".to_owned(), Vec::new()),
        "gradle" => ("gradle".to_owned(), Vec::new()),
        _ => {
            if ws.has_gradlew {
                ("gradlew".to_owned(), Vec::new())
            } else {
                ("blade".to_owned(), vec!["gw".to_owned()])
            }
        }
    }
}

/// Builds the dynamic `ExecutionConfigurations` for a Liferay Workspace project.
pub fn build_execution_configurations(project_root: &str) -> Vec<PluginExecutionConfiguration> {
    let Some(project) = host::project_of(project_root) else {
        return Vec::new();
    };
    let ws = inspect_workspace(&project);
    if !ws.is_liferay_workspace {
        return Vec::new();
    }

    let (runner, prefix_args) = resolve_build_runner(&ws);
    let debug_port = host::setting_number("debugPort").map(|n| n as u16).unwrap_or(8000);
    let mut configs = Vec::new();

    let mut add_gradle_task = |id: &str, name: &str, task: &str, pty: bool| {
        let mut args = prefix_args.clone();
        args.push(task.to_owned());
        configs.push(PluginExecutionConfiguration {
            launch: PluginLaunchConfiguration {
                config: PluginRunConfiguration {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    program: runner.clone(),
                    args,
                    cwd: None,
                    test: false,
                    framework: Some("liferay".to_owned()),
                },
                env: Vec::new(),
                debugger: None,
            },
            output_mode: if pty { OutputMode::Pty } else { OutputMode::Pipes },
        });
    };

    add_gradle_task("liferay-deploy", "Liferay: Deploy Workspace", "deploy", false);
    add_gradle_task("liferay-watch", "Liferay: Watch Modules", "watch", true);
    add_gradle_task("liferay-init-bundle", "Liferay: Init Bundle", "initBundle", false);
    add_gradle_task("liferay-build-service", "Liferay: Build Service", "buildService", false);

    // Server start / debug / stop configurations when a bundle is present
    if let Some(ref srv_dir) = ws.server_dir {
        match ws.server_type {
            ServerType::Tomcat => {
                let bin = format!("{srv_dir}/bin");
                configs.push(PluginExecutionConfiguration {
                    launch: PluginLaunchConfiguration {
                        config: PluginRunConfiguration {
                            id: "liferay-server-start".to_owned(),
                            name: "Liferay Tomcat: Start".to_owned(),
                            program: "catalina.sh".to_owned(),
                            args: vec!["run".to_owned()],
                            cwd: Some(bin.clone()),
                            test: false,
                            framework: Some("liferay-server".to_owned()),
                        },
                        env: Vec::new(),
                        debugger: None,
                    },
                    output_mode: OutputMode::Pipes,
                });
                configs.push(PluginExecutionConfiguration {
                    launch: PluginLaunchConfiguration {
                        config: PluginRunConfiguration {
                            id: "liferay-server-debug".to_owned(),
                            name: format!("Liferay Tomcat: Debug (JDWP :{debug_port})"),
                            program: "catalina.sh".to_owned(),
                            args: vec!["jpda".to_owned(), "run".to_owned()],
                            cwd: Some(bin.clone()),
                            test: false,
                            framework: Some("liferay-server".to_owned()),
                        },
                        env: vec![
                            ("JPDA_ADDRESS".to_owned(), format!("*:{debug_port}")),
                            ("JPDA_TRANSPORT".to_owned(), "dt_socket".to_owned()),
                        ],
                        debugger: None,
                    },
                    output_mode: OutputMode::Pipes,
                });
                configs.push(PluginExecutionConfiguration {
                    launch: PluginLaunchConfiguration {
                        config: PluginRunConfiguration {
                            id: "liferay-server-stop".to_owned(),
                            name: "Liferay Tomcat: Stop".to_owned(),
                            program: "catalina.sh".to_owned(),
                            args: vec!["stop".to_owned()],
                            cwd: Some(bin),
                            test: false,
                            framework: Some("liferay-server".to_owned()),
                        },
                        env: Vec::new(),
                        debugger: None,
                    },
                    output_mode: OutputMode::Pipes,
                });
            }
            ServerType::WildFly => {
                let bin = format!("{srv_dir}/bin");
                configs.push(PluginExecutionConfiguration {
                    launch: PluginLaunchConfiguration {
                        config: PluginRunConfiguration {
                            id: "liferay-server-start".to_owned(),
                            name: "Liferay WildFly: Start".to_owned(),
                            program: "standalone.sh".to_owned(),
                            args: Vec::new(),
                            cwd: Some(bin.clone()),
                            test: false,
                            framework: Some("liferay-server".to_owned()),
                        },
                        env: Vec::new(),
                        debugger: None,
                    },
                    output_mode: OutputMode::Pipes,
                });
                configs.push(PluginExecutionConfiguration {
                    launch: PluginLaunchConfiguration {
                        config: PluginRunConfiguration {
                            id: "liferay-server-debug".to_owned(),
                            name: format!("Liferay WildFly: Debug (JDWP :{debug_port})"),
                            program: "standalone.sh".to_owned(),
                            args: vec!["--debug".to_owned(), debug_port.to_string()],
                            cwd: Some(bin),
                            test: false,
                            framework: Some("liferay-server".to_owned()),
                        },
                        env: Vec::new(),
                        debugger: None,
                    },
                    output_mode: OutputMode::Pipes,
                });
            }
            ServerType::Unknown => {}
        }
    }

    configs
}

/// Runs a Gradle/Blade task (for the whole workspace or a specific module) in a keyed terminal tab.
pub fn run_workspace_task(
    ctx: &Invocation,
    task_name: &str,
    module_arg: Option<&str>,
) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or_else(|| Error::Failed("No open project".into()))?;
    let ws = inspect_workspace(&project);
    let (runner, mut args) = resolve_build_runner(&ws);

    let full_task = if let Some(module_key) = module_arg {
        let rel = module_key.strip_prefix("module:").unwrap_or(module_key);
        let gradle_path = to_gradle_path(rel);
        if gradle_path.is_empty() {
            task_name.to_owned()
        } else {
            format!("{gradle_path}:{task_name}")
        }
    } else if let Some(selected) = ctx.selected_paths().first() {
        let rel = to_relative(&ws.root, selected);
        if let Some(m) = ws.modules.iter().find(|m| rel == m.rel_dir || rel.starts_with(&format!("{}/", m.rel_dir))) {
            format!("{}:{task_name}", m.gradle_path)
        } else {
            task_name.to_owned()
        }
    } else {
        task_name.to_owned()
    };

    args.push(full_task.clone());
    let mut cmd = Command::new(&runner);
    cmd = cmd.args(&args);

    let key = format!("liferay-{task_name}");
    let title = format!("Liferay: {full_task}");
    host::open_terminal_session(&key, &title, &cmd)?;
    Ok(Some(format!("Running `{runner} {}`", args.join(" "))))
}

/// Interactive Blade CLI module generator (`Liferay: Create Module`).
pub fn create_module_wizard(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or_else(|| Error::Failed("No open project".into()))?;
    let ws = inspect_workspace(&project);

    let items: Vec<PickItem> = BLADE_TEMPLATES
        .iter()
        .map(|(k, desc)| PickItem::new(k, k).description(desc))
        .collect();
    let Some(template) = host::pick("Select Liferay Module Template (Blade CLI)", &items)? else {
        return Err(Error::Cancelled);
    };
    let Some(name) = host::input("Module name (e.g. my-portlet)", Some("my-module"))? else {
        return Err(Error::Cancelled);
    };
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("Module name cannot be empty".into()));
    }
    let default_pkg = format!("com.acme.{}", name.replace('-', "."));
    let Some(pkg) = host::input("Base Java package", Some(&default_pkg))? else {
        return Err(Error::Cancelled);
    };

    let mut cmd = Command::new("blade")
        .arg("create")
        .arg("-t")
        .arg(&template)
        .arg("-p")
        .arg(pkg.trim())
        .arg(name);

    // Place in workspace modules dir if it exists
    if project.exists(&ws.modules_dir).unwrap_or(false) {
        cmd = cmd.arg("-d").arg(&ws.modules_dir);
    }

    host::open_terminal_session("liferay-blade-create", &format!("Blade: create {name}"), &cmd)?;
    Ok(Some(format!("Creating Liferay `{template}` module `{name}`")))
}

/// Starts, debugs, or stops the detected Liferay Server (Tomcat / WildFly) or via `blade server`.
pub fn control_server(ctx: &Invocation, action: &str) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or_else(|| Error::Failed("No open project".into()))?;
    let ws = inspect_workspace(&project);
    let debug_port = host::setting_number("debugPort").map(|n| n as u16).unwrap_or(8000);

    if !ws.has_bundle {
        host::notify(
            NotificationLevel::Warning,
            "Liferay Bundle Not Found",
            "No Liferay bundle found in workspace. Run 'Liferay: Init Bundle' first.",
        );
        return Ok(None);
    }

    match (ws.server_type, ws.server_dir.as_deref()) {
        (ServerType::Tomcat, Some(srv_dir)) => {
            let bin = format!("{srv_dir}/bin");
            let (title, cmd) = match action {
                "start" => ("Liferay Tomcat", Command::new("catalina.sh").arg("run")),
                "debug" => (
                    "Liferay Tomcat (Debug)",
                    Command::new("catalina.sh")
                        .arg("jpda")
                        .arg("run")
                        .env("JPDA_ADDRESS", &format!("*:{debug_port}"))
                        .env("JPDA_TRANSPORT", "dt_socket"),
                ),
                "stop" => ("Liferay Tomcat Stop", Command::new("catalina.sh").arg("stop")),
                _ => return Err(Error::Invalid(format!("unknown server action: {action}"))),
            };
            host::open_terminal_session_in(&format!("liferay-server-{action}"), title, &cmd, &bin)?;
            Ok(Some(format!("Liferay Tomcat: {action}")))
        }
        (ServerType::WildFly, Some(srv_dir)) => {
            let bin = format!("{srv_dir}/bin");
            let cmd = match action {
                "start" => Command::new("standalone.sh"),
                "debug" => Command::new("standalone.sh").arg("--debug").arg(&debug_port.to_string()),
                "stop" => Command::new("blade").arg("server").arg("stop"),
                _ => return Err(Error::Invalid(format!("unknown server action: {action}"))),
            };
            if action == "stop" {
                host::open_terminal_session("liferay-server-stop", "Liferay Server Stop", &cmd)?;
            } else {
                host::open_terminal_session_in(&format!("liferay-server-{action}"), "Liferay WildFly", &cmd, &bin)?;
            }
            Ok(Some(format!("Liferay WildFly: {action}")))
        }
        _ => {
            // Fallback to `blade server start|stop`
            let mut cmd = Command::new("blade").arg("server");
            match action {
                "start" => cmd = cmd.arg("run"),
                "debug" => cmd = cmd.arg("run").arg("-d"),
                "stop" => cmd = cmd.arg("stop"),
                _ => return Err(Error::Invalid(format!("unknown server action: {action}"))),
            }
            host::open_terminal_session(&format!("liferay-server-{action}"), "Liferay Server", &cmd)?;
            Ok(Some(format!("Liferay Server (blade): {action}")))
        }
    }
}

/// Opens a streaming log tab tailing `catalina.out` or `liferay.*.log`.
pub fn tail_server_logs(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or_else(|| Error::Failed("No open project".into()))?;
    let ws = inspect_workspace(&project);

    let log_path = if let Some(ref srv_dir) = ws.server_dir {
        match ws.server_type {
            ServerType::Tomcat => format!("{srv_dir}/logs/catalina.out"),
            ServerType::WildFly => format!("{srv_dir}/standalone/log/server.log"),
            ServerType::Unknown => format!("{}/logs/liferay.log", ws.home_dir),
        }
    } else {
        format!("{}/logs/liferay.log", ws.home_dir)
    };

    let log = ProcessLog::new("tail", &["-n", "200", "-f", &log_path]);
    host::open_log_tab("liferay-server-logs", "Liferay Server Logs", &log)?;
    Ok(None)
}

/// `RunAnything` suggestions for `blade ...` and `liferay ...`.
pub fn suggest_run_anything(prefix: &str, text: &str) -> Vec<RunAnythingItem> {
    let candidates: &[(&str, &str)] = if prefix == "blade" {
        &[
            ("blade gw deploy", "Build and deploy all workspace modules"),
            ("blade gw watch", "Watch modules and hot-deploy changes"),
            ("blade gw buildService", "Run Service Builder across modules"),
            ("blade gw initBundle", "Download and initialize Liferay bundle"),
            ("blade server run", "Start Liferay server in foreground"),
            ("blade server run -d", "Start Liferay server in JDWP debug mode"),
            ("blade server stop", "Stop running Liferay server"),
            ("blade create -t mvc-portlet", "Create a new MVC Portlet module"),
            ("blade create -t service-builder", "Create a new Service Builder module"),
            ("blade sh lb", "List OSGi bundles in Gogo shell"),
        ]
    } else {
        &[
            ("liferay deploy", "Deploy workspace modules"),
            ("liferay watch", "Watch and hot-deploy modules"),
            ("liferay buildService", "Run Service Builder"),
            ("liferay initBundle", "Initialize Liferay bundle"),
            ("liferay start", "Start Liferay server"),
            ("liferay debug", "Debug Liferay server (JDWP)"),
            ("liferay stop", "Stop Liferay server"),
        ]
    };

    let lower = text.trim().to_ascii_lowercase();
    candidates
        .iter()
        .filter(|(cmd, _)| lower.is_empty() || cmd.to_ascii_lowercase().starts_with(&lower) || cmd.to_ascii_lowercase().contains(&lower))
        .map(|(cmd, desc)| RunAnythingItem {
            label: (*cmd).to_owned(),
            detail: Some((*desc).to_owned()),
            line: Some((*cmd).to_owned()),
        })
        .collect()
}

/// Executes a `RunAnything` command for `blade ...` or `liferay ...`.
pub fn execute_run_anything(project_root: &str, prefix: &str, line: &str) -> bool {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.is_empty() {
        return false;
    }

    if prefix == "blade" {
        let mut cmd = Command::new("blade");
        for arg in parts.iter().skip(1) {
            cmd = cmd.arg(arg);
        }
        return host::open_terminal_session("liferay-run-anything", line, &cmd).is_ok();
    }

    if prefix == "liferay" && parts.len() >= 2 {
        let sub = parts[1];
        let project: Option<Project> = host::project_of(project_root);
        let ws = project.as_ref().map(inspect_workspace);
        let (runner, mut args) = ws
            .as_ref()
            .map(resolve_build_runner)
            .unwrap_or_else(|| ("blade".to_owned(), vec!["gw".to_owned()]));
        match sub {
            "deploy" | "watch" | "buildService" | "initBundle" => {
                args.push(sub.to_owned());
                let cmd = Command::new(&runner).args(&args);
                return host::open_terminal_session(&format!("liferay-{sub}"), line, &cmd).is_ok();
            }
            "start" => {
                let cmd = Command::new("blade").args(["server", "run"]);
                return host::open_terminal_session("liferay-server-start", "Liferay Server", &cmd).is_ok();
            }
            "debug" => {
                let cmd = Command::new("blade").args(["server", "run", "-d"]);
                return host::open_terminal_session("liferay-server-debug", "Liferay Server (Debug)", &cmd).is_ok();
            }
            "stop" => {
                let cmd = Command::new("blade").args(["server", "stop"]);
                return host::open_terminal_session("liferay-server-stop", "Liferay Server Stop", &cmd).is_ok();
            }
            _ => return false,
        }
    }

    false
}
