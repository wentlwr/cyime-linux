//! `cyime` command line: subcommands talk to the daemon over the control socket and fall
//! back to local stores where that is safe (config, models, backups).

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use cyime_backup::{BackupManager, ConflictMode};
use cyime_config::catalog::json_path;
use cyime_config::{ConfigStore, SettingsCatalog};
use cyime_core::Engine;
use cyime_ipc::ControlClient;
use cyime_media_speech::{FixtureBackend, SpeechWorker};
use cyime_models::{ModelCategory, ModelManager};
use cyime_protocol::*;
use serde_json::{json, Value};

use crate::daemon::{run_daemon, DaemonOptions};
use crate::host::{build_model_manager, resolve_model_catalog};

#[derive(Parser, Debug)]
#[command(name = "cyime", version = env!("CARGO_PKG_VERSION"), about = "CyIME Linux command line and daemon control")]
pub struct Cli {
    /// 输出 JSON（成功为直接 JSON；失败为 {"ok":false,"error":...} 且退出码非 0）
    #[arg(long, global = true)]
    pub json: bool,
    /// 控制 socket 路径（默认取自 XDG/CYIME_HOME）
    #[arg(long, global = true)]
    pub socket: Option<PathBuf>,
    /// 离线模式：不发起任何下载/联网请求
    #[arg(long, global = true)]
    pub offline: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// 启动控制守护进程
    Daemon {
        #[arg(long, conflicts_with = "detach")]
        foreground: bool,
        #[arg(long)]
        detach: bool,
    },
    /// 守护进程存活探测
    Ping,
    /// 守护进程与引擎状态
    Status,
    /// 引擎统计
    Stats,
    /// 环境与依赖诊断
    Diagnose,
    /// 部署与安装布局检查
    Deploy {
        #[command(subcommand)]
        cmd: DeployCmd,
    },
    /// 订阅/读取引擎事件（简单轮询实现）
    Event {
        #[arg(long)]
        follow: bool,
    },
    /// 配置读取/修改/搜索/重置
    Config {
        #[command(subcommand)]
        cmd: ConfigCmd,
    },
    /// 方案（schema）列表与切换
    Schema {
        #[command(subcommand)]
        cmd: SchemaCmd,
    },
    /// 备份创建/校验/恢复
    Backup {
        #[command(subcommand)]
        cmd: BackupCmd,
    },
    /// 模型目录与安装管理
    Models {
        #[command(subcommand)]
        cmd: ModelsCmd,
    },
    /// 听写（离线 fixture 后端）
    Dictate {
        #[arg(long)]
        seconds: Option<u64>,
        #[arg(long)]
        fixture_text: Option<String>,
    },
    /// 语音：音频文件转写（fixture 后端；sherpa 未编译时注明）
    Speech {
        #[command(subcommand)]
        cmd: SpeechCmd,
    },
    /// 已迁移/排除功能清单
    Audit,
}

#[derive(Subcommand, Debug)]
pub enum DeployCmd {
    /// 检查安装布局（有 packaging/check-layout.sh 则调用）
    Check,
}

#[derive(Subcommand, Debug)]
pub enum ConfigCmd {
    /// Print the compiled defaults without accessing or modifying a profile.
    Defaults,
    /// Apply a JSON map of editable dotted paths as one transaction.
    Patch {
        changes: String,
    },
    Get {
        path: Option<String>,
    },
    Set {
        path: String,
        value: String,
    },
    Search {
        query: String,
    },
    Reset,
}

#[derive(Subcommand, Debug)]
pub enum SchemaCmd {
    List,
    Set { id: String },
}

#[derive(Subcommand, Debug)]
pub enum BackupCmd {
    Create {
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "OUT")]
        portable: Option<String>,
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "OUT")]
        full: Option<String>,
        #[arg(long)]
        dest: Option<PathBuf>,
        #[arg(long)]
        scope: Option<String>,
    },
    Verify {
        file: PathBuf,
    },
    Restore {
        file: PathBuf,
        #[arg(long)]
        mode: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ModelsCmd {
    List,
    Install {
        id: String,
    },
    #[command(name = "install-from")]
    InstallFrom {
        id: String,
        dir: PathBuf,
    },
    Verify {
        id: String,
    },
    Uninstall {
        id: String,
    },
    Rollback {
        id: String,
    },
    Activate {
        id: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum SpeechCmd {
    Transcribe {
        wav: PathBuf,
        #[arg(long)]
        srt: Option<PathBuf>,
    },
}

pub struct Ctx {
    pub paths: XdgPaths,
    pub socket: PathBuf,
    pub json: bool,
    pub offline: bool,
}

impl Ctx {
    fn emit(&self, value: Value) {
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "null".into())
        );
    }

    fn out(&self, value: Value, text: impl FnOnce() -> String) {
        if self.json {
            self.emit(value);
        } else {
            println!("{}", text());
        }
    }

    fn connect(&self) -> Result<ControlClient, String> {
        ControlClient::connect(&self.socket)
            .map_err(|e| format!("daemon not running (socket {}): {e}", self.socket.display()))
    }

    fn try_connect(&self) -> Option<ControlClient> {
        ControlClient::connect(&self.socket).ok()
    }

    fn rpc(&self, req: ControlRequest) -> Result<ControlSuccess, String> {
        let mut client = self.connect()?;
        match client
            .request(req)
            .map_err(|e| format!("control request failed: {e}"))?
        {
            ControlResponse::Ok { payload } => Ok(payload),
            ControlResponse::Err(e) => Err(format!("{:?}: {}", e.code, e.message)),
        }
    }

    fn request_on(
        client: &mut ControlClient,
        req: ControlRequest,
    ) -> Result<ControlSuccess, String> {
        match client
            .request(req)
            .map_err(|e| format!("control request failed: {e}"))?
        {
            ControlResponse::Ok { payload } => Ok(payload),
            ControlResponse::Err(e) => Err(format!("{:?}: {}", e.code, e.message)),
        }
    }
}

pub fn run_from_env() -> i32 {
    let cli = Cli::parse();
    let json = cli.json;
    match dispatch(cli) {
        Ok(code) => code,
        Err(e) => {
            if json {
                println!("{}", json!({"ok": false, "error": e}));
            } else {
                eprintln!("error: {e}");
            }
            1
        }
    }
}

fn truthy_env(name: &str) -> bool {
    matches!(
        std::env::var(name)
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn dispatch(cli: Cli) -> Result<i32, String> {
    let paths = XdgPaths::from_env();
    let socket = match &cli.socket {
        Some(p) if !p.as_os_str().is_empty() => p.clone(),
        _ => paths.control_socket(),
    };
    let offline = cli.offline || truthy_env("CYIME_OFFLINE") || cfg!(feature = "offline");
    let ctx = Ctx {
        paths,
        socket,
        json: cli.json,
        offline,
    };
    match cli.command {
        Command::Daemon { foreground, detach } => {
            let opts = DaemonOptions {
                socket: cli.socket.clone(),
                offline,
                detach,
                foreground,
            };
            if !detach && !ctx.json {
                eprintln!("cyime daemon listening on {}", ctx.socket.display());
            }
            run_daemon(ctx.paths.clone(), opts).map_err(|e| format!("{e:#}"))?;
            Ok(0)
        }
        Command::Ping => cmd_ping(&ctx),
        Command::Status => cmd_status(&ctx),
        Command::Stats => cmd_stats(&ctx),
        Command::Diagnose => cmd_diagnose(&ctx),
        Command::Deploy { cmd } => match cmd {
            DeployCmd::Check => cmd_deploy_check(&ctx),
        },
        Command::Event { follow } => cmd_event(&ctx, follow),
        Command::Config { cmd } => cmd_config(&ctx, cmd),
        Command::Schema { cmd } => cmd_schema(&ctx, cmd),
        Command::Backup { cmd } => cmd_backup(&ctx, cmd),
        Command::Models { cmd } => cmd_models(&ctx, cmd),
        Command::Dictate {
            seconds,
            fixture_text,
        } => cmd_dictate(&ctx, seconds, fixture_text),
        Command::Speech { cmd } => match cmd {
            SpeechCmd::Transcribe { wav, srt } => cmd_transcribe(&ctx, &wav, srt.as_deref()),
        },
        Command::Audit => cmd_audit(&ctx),
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn cmd_ping(ctx: &Ctx) -> Result<i32, String> {
    let payload = match ctx.rpc(ControlRequest::Ping)? {
        ControlSuccess::Pong {
            version,
            protocol_version,
            rime_ready,
            uptime_ms,
        } => json!({
            "version": version,
            "protocol_version": protocol_version,
            "rime_ready": rime_ready,
            "uptime_ms": uptime_ms,
        }),
        other => return Err(format!("unexpected response: {other:?}")),
    };
    let text = format!(
        "pong from {} (protocol {}, rime_ready={}, uptime={}ms)",
        payload["version"].as_str().unwrap_or("?"),
        payload["protocol_version"],
        payload["rime_ready"],
        payload["uptime_ms"]
    );
    ctx.out(payload, || text);
    Ok(0)
}

fn cpu_arch() -> &'static str {
    std::env::consts::ARCH
}

fn cmd_status(ctx: &Ctx) -> Result<i32, String> {
    let mut value = json!({
        "running": false,
        "socket": ctx.socket.display().to_string(),
        "arch": cpu_arch(),
        "offline": ctx.offline,
    });
    if let Some(mut client) = ctx.try_connect() {
        let ping = Ctx::request_on(&mut client, ControlRequest::Ping);
        let snap = Ctx::request_on(&mut client, ControlRequest::GetSnapshot);
        if let (
            Ok(ControlSuccess::Pong {
                version,
                protocol_version,
                rime_ready,
                uptime_ms,
            }),
            Ok(ControlSuccess::Snapshot(snap)),
        ) = (ping, snap)
        {
            let pid = fs::read_to_string(ctx.paths.pid_file())
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok());
            value = json!({
                "running": true,
                "socket": ctx.socket.display().to_string(),
                "pid": pid,
                "version": version,
                "protocol_version": protocol_version,
                "rime_ready": rime_ready,
                "uptime_ms": uptime_ms,
                "schema": snap.schema_id,
                "schema_name": snap.schema_name,
                "revision": snap.revision,
                "composing": snap.composing,
                "input_code": snap.input_code,
                "preedit": snap.preedit.text,
                "candidate_count": snap.candidates.len(),
                "config_path": ctx.paths.config_file().display().to_string(),
            });
        }
    }
    let text = if value["running"] == true {
        format!(
            "daemon running at {} (pid {}, version {}, schema {})",
            ctx.socket.display(),
            value["pid"],
            value["version"].as_str().unwrap_or("?"),
            value["schema"].as_str().unwrap_or("?")
        )
    } else {
        format!("daemon not running (socket {})", ctx.socket.display())
    };
    ctx.out(value, || text);
    Ok(0)
}

fn cmd_stats(ctx: &Ctx) -> Result<i32, String> {
    let payload = match ctx.rpc(ControlRequest::GetStats)? {
        ControlSuccess::Stats(stats) => to_value(&stats),
        other => return Err(format!("unexpected response: {other:?}")),
    };
    let text = format!(
        "uptime={}ms keys_routed={} commits={} candidates_committed={} asr_sessions={}",
        payload["uptime_ms"],
        payload["keys_routed"],
        payload["commits"],
        payload["candidates_committed"],
        payload["asr_sessions"]
    );
    ctx.out(payload, || text);
    Ok(0)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn mode_string(path: &Path) -> Option<String> {
    fs::metadata(path)
        .ok()
        .map(|m| format!("{:o}", m.mode() & 0o777))
}

fn cmd_diagnose(ctx: &Ctx) -> Result<i32, String> {
    let mut checks: Vec<Value> = Vec::new();
    let socket_parent = ctx.socket.parent().unwrap_or_else(|| Path::new("."));
    let socket_exists = ctx.socket.exists();
    let daemon_ok = ctx.try_connect().is_some();
    checks.push(
        json!({"name": "socket", "ok": socket_exists, "detail": ctx.socket.display().to_string()}),
    );
    checks.push(json!({"name": "daemon", "ok": daemon_ok, "detail": if daemon_ok { "control socket reachable" } else { "daemon not running" }}));

    let config_path = ctx.paths.config_file();
    let config_check = ConfigStore::load_from_path(&config_path);
    let config_ok = config_check.is_ok();
    let config_detail = match &config_check {
        Ok(_) => config_path.display().to_string(),
        Err(e) => format!("{}: {e}", config_path.display()),
    };
    let warnings: Vec<String> = match &config_check {
        Ok(_) => Vec::new(),
        Err(e) => vec![e.to_string()],
    };
    checks.push(json!({"name": "config", "ok": config_ok, "detail": config_detail}));

    let dirs = json!({
        "config": ctx.paths.config_dir().display().to_string(),
        "data": ctx.paths.data_dir().display().to_string(),
        "models": ctx.paths.models_dir().display().to_string(),
        "backups": ctx.paths.backups_dir().display().to_string(),
        "runtime": ctx.paths.runtime_dir().display().to_string(),
        "lock": ctx.paths.lock_file().display().to_string(),
        "pid": ctx.paths.pid_file().display().to_string(),
    });
    for (name, p) in [
        ("config_dir", ctx.paths.config_dir()),
        ("data_dir", ctx.paths.data_dir()),
        ("runtime_dir", ctx.paths.runtime_dir()),
    ] {
        checks.push(json!({"name": name, "ok": p.is_dir(), "detail": p.display().to_string()}));
    }

    let models = match resolve_model_catalog(&ctx.paths) {
        Ok(cat) => json!({"catalog_found": true, "entries": cat.entries().len()}),
        Err(e) => json!({"catalog_found": false, "error": e}),
    };
    checks.push(json!({"name": "model_catalog", "ok": models["catalog_found"] == true, "detail": models.to_string()}));

    let rime = json!({"ready": false, "compiled": false});
    let fcitx5 = json!({
        "installed": find_in_path("fcitx5").is_some(),
        "addon_dir": Path::new("/usr/lib/x86_64-linux-gnu/fcitx5").is_dir() || Path::new("/usr/lib/fcitx5").is_dir(),
    });
    let permissions = json!({
        "socket": mode_string(&ctx.socket),
        "socket_parent": mode_string(socket_parent),
        "config_file": mode_string(&config_path),
        "readable_socket_parent": fs::metadata(socket_parent).is_ok(),
    });
    let report = json!({
        "daemon": {"running": daemon_ok, "socket": ctx.socket.display().to_string(), "pid": fs::read_to_string(ctx.paths.pid_file()).ok().and_then(|s| s.trim().parse::<u32>().ok())},
        "config": {"path": config_path.display().to_string(), "ok": config_ok, "warnings": warnings},
        "dirs": dirs,
        "models": models,
        "rime": rime,
        "fcitx5": fcitx5,
        "permissions": permissions,
        "checks": checks,
    });
    let text = |c: &Value| -> String {
        c["checks"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|x| {
                        format!(
                            "[{}] {}: {}",
                            if x["ok"] == true { "ok" } else { "!!" },
                            x["name"].as_str().unwrap_or(""),
                            x["detail"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    };
    ctx.out(report, || text(&json!({"checks": checks})));
    Ok(0)
}

fn cmd_deploy_check(ctx: &Ctx) -> Result<i32, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin = exe.parent().ok_or("missing executable directory")?;
    let prefix = bin.parent().ok_or("missing install prefix")?;
    let script = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/check-layout.sh"));
    let mut checks: Vec<Value> = Vec::new();
    if option_env!("CYIME_PACKAGED").is_none() && !bin.ends_with("bin") && script.is_file() {
        let output = std::process::Command::new("bash")
            .arg(script)
            .arg("--source")
            .output();
        match output {
            Ok(out) => {
                let detail = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                checks.push(json!({"name": "packaging/check-layout.sh", "ok": out.status.success(), "detail": detail.trim()}));
            }
            Err(e) => checks.push(json!({"name": "packaging/check-layout.sh", "ok": false, "detail": format!("spawn failed: {e}")})),
        }
    } else {
        let data = prefix.join("share/cyime");
        let unit = prefix.join("lib/systemd/user/cyime-daemon.service");
        checks
            .push(json!({"name": "bin", "ok": exe.is_file(), "detail": exe.display().to_string()}));
        checks.push(json!({"name": "share", "ok": data.is_dir(), "detail": data.display().to_string()}));
        checks.push(json!({"name": "systemd unit", "ok": unit.is_file(), "detail": unit.display().to_string()}));
    }
    let ok = checks.iter().all(|c| c["ok"] == true);
    let report = json!({"ok": ok, "checks": checks});
    let text = checks
        .iter()
        .map(|c| {
            format!(
                "[{}] {}",
                if c["ok"] == true { "ok" } else { "FAIL" },
                c["name"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    ctx.out(report, || text);
    Ok(if ok { 0 } else { 1 })
}

fn cmd_event(ctx: &Ctx, follow: bool) -> Result<i32, String> {
    let mut last_revision: Option<u64> = None;
    let mut client: Option<ControlClient> = None;
    loop {
        if client.is_none() {
            client = ctx.try_connect();
        }
        let Some(active) = client.as_mut() else {
            if !follow {
                return Err(format!(
                    "daemon not running (socket {})",
                    ctx.socket.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let snap = match Ctx::request_on(active, ControlRequest::GetSnapshot) {
            Ok(ControlSuccess::Snapshot(s)) => s,
            Ok(other) => return Err(format!("unexpected response: {other:?}")),
            Err(e) => {
                if !follow {
                    return Err(e);
                }
                client = None;
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
        };
        if last_revision != Some(snap.revision) || !follow {
            let event = json!({
                "type": "snapshot",
                "revision": snap.revision,
                "schema": snap.schema_id,
                "composing": snap.composing,
                "input_code": snap.input_code,
                "preedit": snap.preedit.text,
                "candidates": snap.candidates.iter().map(|c| c.text.clone()).collect::<Vec<_>>(),
            });
            if ctx.json {
                println!("{}", serde_json::to_string(&event).unwrap_or_default());
            } else {
                println!(
                    "revision={} schema={} composing={} code={} preedit={}",
                    snap.revision,
                    snap.schema_id,
                    snap.composing,
                    snap.input_code,
                    snap.preedit.text
                );
            }
            last_revision = Some(snap.revision);
        }
        if !follow {
            return Ok(0);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn cmd_config(ctx: &Ctx, cmd: ConfigCmd) -> Result<i32, String> {
    let store = ConfigStore::new(ctx.paths.clone());
    match cmd {
        ConfigCmd::Defaults => {
            let value = to_value(&Config::default());
            ctx.out(value.clone(), || {
                serde_json::to_string_pretty(&value).unwrap_or_default()
            });
            Ok(0)
        }
        ConfigCmd::Patch { changes } => {
            let patch: cyime_config::ConfigPatchMap =
                serde_json::from_str(&changes).map_err(|e| format!("invalid patch: {e}"))?;
            let config = if let Some(mut client) = ctx.try_connect() {
                match Ctx::request_on(
                    &mut client,
                    ControlRequest::PatchConfig {
                        patch: to_value(&patch),
                    },
                )? {
                    ControlSuccess::Config(c) => c,
                    _ => return Err("unexpected patch response".into()),
                }
            } else {
                store.patch(&patch).map_err(|e| e.to_string())?
            };
            ctx.out(to_value(&config), || "configuration applied".into());
            Ok(0)
        }
        ConfigCmd::Get { path } => {
            let value = if let Some(mut client) = ctx.try_connect() {
                match Ctx::request_on(&mut client, ControlRequest::GetConfig)? {
                    ControlSuccess::Config(c) => to_value(&c),
                    other => return Err(format!("unexpected response: {other:?}")),
                }
            } else {
                to_value(&store.load())
            };
            let out = match path {
                Some(p) => json_path(&value, &p)
                    .cloned()
                    .ok_or_else(|| format!("unknown config path: {p}"))?,
                None => value,
            };
            ctx.out(out.clone(), || {
                serde_json::to_string_pretty(&out).unwrap_or_default()
            });
            Ok(0)
        }
        ConfigCmd::Set { path, value } => {
            let parsed: Value =
                serde_json::from_str(&value).unwrap_or(Value::String(value.clone()));
            let mut map: BTreeMap<String, Value> = BTreeMap::new();
            map.insert(path.clone(), parsed.clone());
            let (new_value, via_daemon) = if let Some(mut client) = ctx.try_connect() {
                match Ctx::request_on(
                    &mut client,
                    ControlRequest::PatchConfig {
                        patch: serde_json::to_value(&map).unwrap_or(Value::Null),
                    },
                )? {
                    ControlSuccess::Config(c) => {
                        let v = to_value(&c);
                        (
                            json_path(&v, &path).cloned().unwrap_or(parsed.clone()),
                            true,
                        )
                    }
                    other => return Err(format!("unexpected response: {other:?}")),
                }
            } else {
                let c = store.patch(&map).map_err(|e| e.to_string())?;
                let v = to_value(&c);
                (
                    json_path(&v, &path).cloned().unwrap_or(parsed.clone()),
                    false,
                )
            };
            let out = json!({"path": path, "value": new_value, "daemon": via_daemon});
            ctx.out(out, || {
                format!(
                    "{path} = {} ({})",
                    new_value,
                    if via_daemon {
                        "daemon"
                    } else {
                        "written locally; daemon not running"
                    }
                )
            });
            Ok(0)
        }
        ConfigCmd::Search { query } => {
            let config = store.load();
            let hits = SettingsCatalog::from_config(&config).search(&query);
            let out = to_value(&hits);
            ctx.out(out, || {
                hits.iter()
                    .map(|h| format!("{}  {}  = {}", h.path, h.label_zh, h.value_json))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(0)
        }
        ConfigCmd::Reset => {
            let default = Config::default();
            let via_daemon = if let Some(mut client) = ctx.try_connect() {
                match Ctx::request_on(
                    &mut client,
                    ControlRequest::SetConfig {
                        config: default.clone(),
                    },
                )? {
                    ControlSuccess::Config(_) => true,
                    other => return Err(format!("unexpected response: {other:?}")),
                }
            } else {
                store.save(&default).map_err(|e| e.to_string())?;
                false
            };
            let out = json!({"reset": true, "daemon": via_daemon});
            ctx.out(out, || {
                format!(
                    "configuration reset to defaults ({})",
                    if via_daemon {
                        "daemon"
                    } else {
                        "local; daemon not running"
                    }
                )
            });
            Ok(0)
        }
    }
}

fn cmd_schema(ctx: &Ctx, cmd: SchemaCmd) -> Result<i32, String> {
    match cmd {
        SchemaCmd::List => {
            let (active, schemas) = if let Some(client) = ctx.try_connect() {
                let mut client = client;
                match Ctx::request_on(&mut client, ControlRequest::ListSchemas)? {
                    ControlSuccess::Schemas { active, schemas } => (active, schemas),
                    other => return Err(format!("unexpected response: {other:?}")),
                }
            } else {
                let config = ConfigStore::new(ctx.paths.clone()).load();
                let engine = Engine::with_dicts(config);
                (engine.snapshot().schema_id, engine.schemas())
            };
            let out = json!({"active": active, "schemas": to_value(&schemas)});
            ctx.out(out, || {
                schemas
                    .iter()
                    .map(|s| {
                        format!(
                            "{} {} ({})",
                            if s.id == active { "*" } else { " " },
                            s.id,
                            s.name
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(0)
        }
        SchemaCmd::Set { id } => {
            match ctx.rpc(ControlRequest::SetSchema { schema: id.clone() })? {
                ControlSuccess::Schemas { active, .. } => {
                    let out = json!({"active": active, "accepted": true});
                    ctx.out(out, || format!("active schema: {active}"));
                    Ok(0)
                }
                other => Err(format!("unexpected response: {other:?}")),
            }
        }
    }
}

fn parse_scope(scope: Option<&str>) -> Result<BackupScope, String> {
    let s = match scope {
        None => return Ok(BackupScope::All),
        Some(s) => s.trim().to_ascii_lowercase().replace('-', "_"),
    };
    match s.as_str() {
        "all" => Ok(BackupScope::All),
        "settings" => Ok(BackupScope::Settings),
        "rime_user" | "rime" => Ok(BackupScope::RimeUser),
        "speech_config" | "speech" => Ok(BackupScope::SpeechConfig),
        "models" => Ok(BackupScope::Models),
        other => Err(format!("unknown backup scope: {other}")),
    }
}

fn parse_mode(mode: Option<&str>) -> Result<ConflictMode, String> {
    match mode.map(|m| m.trim().to_ascii_lowercase()) {
        None => Ok(ConflictMode::Merge),
        Some(m) => match m.replace('_', "-").as_str() {
            "merge" => Ok(ConflictMode::Merge),
            "replace" => Ok(ConflictMode::Replace),
            "settings-only" => Ok(ConflictMode::SettingsOnly),
            other => Err(format!("unknown restore mode: {other}")),
        },
    }
}

fn cmd_backup(ctx: &Ctx, cmd: BackupCmd) -> Result<i32, String> {
    let manager = BackupManager::new(ctx.paths.clone());
    match cmd {
        BackupCmd::Create {
            portable,
            full,
            dest,
            scope,
        } => {
            if portable.is_some() && full.is_some() {
                return Err("--portable and --full are mutually exclusive".into());
            }
            let is_portable = match (&portable, &full) {
                (Some(_), _) => true,
                (_, Some(_)) => false,
                _ => dest
                    .as_ref()
                    .map(|d| d.extension().map(|e| e == "json").unwrap_or(false))
                    .unwrap_or(false),
            };
            let explicit = portable
                .as_ref()
                .or(full.as_ref())
                .and_then(|s| {
                    if s.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(s))
                    }
                })
                .or_else(|| dest.clone());
            if dest.is_some()
                && portable
                    .as_ref()
                    .or(full.as_ref())
                    .is_some_and(|v| !v.is_empty())
            {
                return Err("specify only one output path".into());
            }
            let selected = scope.as_deref().map(|s| parse_scope(Some(s))).transpose()?;
            let report = manager
                .create(is_portable, selected, explicit)
                .map_err(|e| e.to_string())?;
            ctx.out(to_value(&report), || {
                format!(
                    "backup written: {} ({} files, {} bytes)",
                    report.archive_path,
                    report.files.len(),
                    report.total_bytes
                )
            });
            Ok(0)
        }
        BackupCmd::Verify { file } => {
            let report = manager.verify(&file).map_err(|e| e.to_string())?;
            let out = to_value(&report);
            ctx.out(out, || {
                format!(
                    "verify {}: {} ({} files checked{})",
                    file.display(),
                    if report.ok { "ok" } else { "FAILED" },
                    report.checked_files,
                    if report.problems.is_empty() {
                        String::new()
                    } else {
                        format!(", problems: {}", report.problems.join("; "))
                    }
                )
            });
            Ok(if report.ok { 0 } else { 1 })
        }
        BackupCmd::Restore {
            file,
            mode,
            dry_run,
        } => {
            let mode = parse_mode(mode.as_deref())?;
            let report = manager
                .restore(&file, dry_run, mode)
                .map_err(|e| e.to_string())?;
            if !dry_run {
                if let Some(mut client) = ctx.try_connect() {
                    if let Err(e) = Ctx::request_on(&mut client, ControlRequest::ReloadConfig) {
                        return Err(format!(
                            "restore completed on disk, but the running daemon reload failed: {e}"
                        ));
                    }
                }
            }
            let out = to_value(&report);
            ctx.out(out, || {
                format!(
                    "restore {}: {}{} restored, {} skipped, {} conflicts",
                    file.display(),
                    if report.dry_run { "[dry-run] " } else { "" },
                    report.restored_files.len(),
                    report.skipped_files.len(),
                    report.conflicts.len()
                )
            });
            Ok(0)
        }
    }
}

fn model_manager(ctx: &Ctx) -> Result<ModelManager, String> {
    build_model_manager(&ctx.paths, ctx.offline)
}

fn set_speech_model_dir(ctx: &Ctx, value: &str) -> Result<bool, String> {
    let store = ConfigStore::new(ctx.paths.clone());
    let parsed = json!(value);
    let mut map: BTreeMap<String, Value> = BTreeMap::new();
    map.insert("speech.model_dir".into(), parsed);
    if let Some(mut client) = ctx.try_connect() {
        match Ctx::request_on(
            &mut client,
            ControlRequest::PatchConfig {
                patch: serde_json::to_value(&map).unwrap_or(Value::Null),
            },
        )? {
            ControlSuccess::Config(_) => Ok(true),
            other => Err(format!("unexpected response: {other:?}")),
        }
    } else {
        store.patch(&map).map_err(|e| e.to_string())?;
        Ok(false)
    }
}

fn activate_speech_model(ctx: &Ctx, manager: &ModelManager, id: &str) -> Result<(), String> {
    let Some(entry) = manager.catalog().get(id) else {
        return Ok(());
    };
    if entry.category != ModelCategory::Speech {
        return Ok(());
    }
    let dir = match manager.installed_dir(id) {
        Some(dir) => dir.display().to_string(),
        None if entry.bundled => String::new(),
        None => return Ok(()),
    };
    set_speech_model_dir(ctx, &dir).map(|_| ())
}

fn cmd_models(ctx: &Ctx, cmd: ModelsCmd) -> Result<i32, String> {
    let mut manager = model_manager(ctx)?;
    match cmd {
        ModelsCmd::List => {
            let mut list = manager.list();
            let config = {
                // read current config through daemon when available
                if let Some(mut client) = ctx.try_connect() {
                    match Ctx::request_on(&mut client, ControlRequest::GetConfig)? {
                        ControlSuccess::Config(c) => c,
                        other => return Err(format!("unexpected response: {other:?}")),
                    }
                } else {
                    ConfigStore::new(ctx.paths.clone()).load()
                }
            };
            let active_dir = crate::host::resolve_speech_model_dir(&ctx.paths, &config.speech);
            for m in &mut list {
                if m.category == ModelCategory::Speech {
                    if let (Some(active), Some(installed)) = (&active_dir, &m.installed_path) {
                        m.active = active == installed;
                        if !m.active {
                            if let (Ok(a), Ok(b)) =
                                (active.canonicalize(), installed.canonicalize())
                            {
                                m.active = a == b;
                            }
                        }
                    }
                }
            }
            let out = to_value(&list);
            ctx.out(out, || {
                list.iter()
                    .map(|m| {
                        format!(
                            "{}{}  {:?}  {}{}  {} bytes  {}",
                            if m.active { "* " } else { "  " },
                            m.id,
                            m.status,
                            m.version,
                            m.installed_version
                                .as_ref()
                                .map(|v| format!(" (installed {v})"))
                                .unwrap_or_default(),
                            m.size_bytes,
                            m.name
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(0)
        }
        ModelsCmd::Install { id } => {
            let report = manager.install(&id).map_err(|e| e.to_string())?;
            activate_speech_model(ctx, &manager, &id)?;
            let out = to_value(&report);
            ctx.out(out, || {
                format!(
                    "installed {} {} at {}",
                    report.id,
                    report.version,
                    report.path.display()
                )
            });
            Ok(0)
        }
        ModelsCmd::InstallFrom { id, dir } => {
            let report = manager
                .install_from_dir(&id, &dir)
                .map_err(|e| e.to_string())?;
            activate_speech_model(ctx, &manager, &id)?;
            let out = to_value(&report);
            ctx.out(out, || {
                format!(
                    "installed {} {} from {}",
                    report.id,
                    report.version,
                    dir.display()
                )
            });
            Ok(0)
        }
        ModelsCmd::Verify { id } => {
            let report = manager.verify(&id).map_err(|e| e.to_string())?;
            let mut out = to_value(&report);
            out["id"] = json!(id);
            ctx.out(out, || {
                format!(
                    "verify {}: {} ({} files checked{})",
                    id,
                    if report.ok { "ok" } else { "FAILED" },
                    report.checked_files,
                    if report.problems.is_empty() {
                        String::new()
                    } else {
                        format!(", problems: {}", report.problems.join("; "))
                    }
                )
            });
            Ok(if report.ok { 0 } else { 1 })
        }
        ModelsCmd::Uninstall { id } => {
            let entry = manager.catalog().get(&id).cloned();
            let installed_path = manager.installed_dir(&id);
            let was_active = if let (Some(entry), Some(installed_path)) = (&entry, &installed_path)
            {
                if entry.category == ModelCategory::Speech {
                    let config = if let Some(mut client) = ctx.try_connect() {
                        match Ctx::request_on(&mut client, ControlRequest::GetConfig)? {
                            ControlSuccess::Config(c) => c,
                            other => return Err(format!("unexpected response: {other:?}")),
                        }
                    } else {
                        ConfigStore::new(ctx.paths.clone()).load()
                    };
                    let configured = cyime_protocol::expand_tilde(&config.speech.model_dir);
                    !config.speech.model_dir.trim().is_empty()
                        && (configured == *installed_path
                            || matches!((configured.canonicalize(), installed_path.canonicalize()), (Ok(a), Ok(b)) if a == b))
                } else {
                    false
                }
            } else {
                false
            };
            manager.uninstall(&id).map_err(|e| e.to_string())?;
            if was_active {
                set_speech_model_dir(ctx, "")?;
            }
            let out = json!({"id": id, "uninstalled": true});
            ctx.out(out, || format!("uninstalled {id}"));
            Ok(0)
        }
        ModelsCmd::Rollback { id } => {
            manager.rollback(&id).map_err(|e| e.to_string())?;
            activate_speech_model(ctx, &manager, &id)?;
            let out = json!({"id": id, "rolled_back": true});
            ctx.out(out, || format!("rolled back {id}"));
            Ok(0)
        }
        ModelsCmd::Activate { id } => {
            let entry = manager
                .catalog()
                .get(&id)
                .cloned()
                .ok_or_else(|| format!("unknown model '{id}'"))?;
            if entry.category != ModelCategory::Speech {
                return Err(format!("model '{id}' is not a speech model"));
            }
            let dir = manager
                .available_dir(&id)
                .ok_or_else(|| format!("model '{id}' is not installed"))?;
            let value = if manager.installed_dir(&id).is_some() {
                dir.display().to_string()
            } else {
                String::new()
            };
            let via_daemon = set_speech_model_dir(ctx, &value)?;
            let out =
                json!({"id": id, "activated": true, "model_dir": value, "daemon": via_daemon});
            ctx.out(out, || {
                format!(
                    "activated {} ({})",
                    id,
                    if value.is_empty() { "bundled" } else { &value }
                )
            });
            Ok(0)
        }
    }
}

fn dictation_result(events: &[SpeechEvent]) -> Result<Option<String>, String> {
    let mut result = None;
    for event in events {
        match event {
            SpeechEvent::Error { code, .. } => return Err(format!("dictation failed: {code}")),
            SpeechEvent::SessionState {
                state: SpeechSessionState::Failed,
                ..
            } => return Err("dictation failed".into()),
            SpeechEvent::SessionState {
                state: SpeechSessionState::Cancelled,
                ..
            } => return Err("dictation cancelled".into()),
            SpeechEvent::SessionState {
                state: SpeechSessionState::Finished,
                ..
            } if result.is_none() => return Err("dictation finished without a final result".into()),
            SpeechEvent::Final { text, .. } => result = Some(text.clone()),
            _ => {}
        }
    }
    Ok(result)
}

fn start_dictation(client: &mut ControlClient) -> Result<u64, String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let reply = client
            .request(ControlRequest::DictationStart {
                mode: SpeechMode::Dictation,
                language: None,
            })
            .map_err(|e| e.to_string())?;
        match reply.into_result() {
            Ok(ControlSuccess::DictationStarted(r)) => return Ok(r.session_id),
            Err(e)
                if e.code == ControlStatus::Busy
                    && e.message == "speech_model_loading"
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e.message),
            _ => return Err("unexpected start response".into()),
        }
    }
}

fn cmd_dictate(
    ctx: &Ctx,
    seconds: Option<u64>,
    fixture_text: Option<String>,
) -> Result<i32, String> {
    let secs = seconds.unwrap_or(2).clamp(1, 60);
    if let Some(mut client) = ctx.try_connect() {
        let sid = start_dictation(&mut client)?;
        let mut events: Vec<SpeechEvent> = Vec::new();
        let pcm = encode_fixture_pcm(secs);
        match Ctx::request_on(
            &mut client,
            ControlRequest::DictationChunk {
                session_id: sid,
                pcm_s16le_b64: pcm,
            },
        )? {
            ControlSuccess::DictationEvents { events: e } => events.extend(e),
            other => return Err(format!("unexpected response: {other:?}")),
        }
        if dictation_result(&events)?.is_none() {
            match Ctx::request_on(
                &mut client,
                ControlRequest::DictationStop { session_id: sid },
            )? {
                ControlSuccess::DictationEvents { events: e } => events.extend(e),
                _ => return Err("unexpected stop response".into()),
            }
        }
        let deadline = Instant::now() + Duration::from_secs(secs.min(10) + 2);
        let text = loop {
            if let Some(text) = dictation_result(&events)? {
                break text;
            }
            if Instant::now() >= deadline {
                let _ = client.request(ControlRequest::DictationCancel { session_id: sid });
                return Err("dictation timed out".into());
            }
            match Ctx::request_on(
                &mut client,
                ControlRequest::DictationPoll { session_id: sid },
            )? {
                ControlSuccess::DictationEvents { events: e } if e.is_empty() => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                ControlSuccess::DictationEvents { events: e } => events.extend(e),
                _ => return Err("unexpected poll response".into()),
            }
        };
        let out = json!({"session_id": sid, "text": text, "events": to_value(&events)});
        ctx.out(out, || text.clone());
        Ok(0)
    } else {
        let backend = match fixture_text {
            Some(t) => FixtureBackend::new().with_reply(t),
            None => FixtureBackend::new(),
        };
        let cfg = ConfigStore::load_from_path(&ctx.paths.config_file())
            .map_err(|e| e.to_string())?
            .speech;
        if !cfg.enabled {
            return Err("speech_disabled".into());
        }
        let mut worker = SpeechWorker::new(backend);
        worker.set_dictation_options(cfg.max_seconds, cfg.partial_results);
        let mut events: Vec<SpeechEvent> = Vec::new();
        events.extend(worker.handle(SpeechRequest::LoadModel(SpeechModelConfig {
            model_dir: "fixture".into(),
            language: "zh".into(),
            punctuation: true,
            vad: true,
        })));
        events.extend(worker.handle(SpeechRequest::StartSession {
            session_id: 1,
            mode: SpeechMode::Dictation,
            sample_rate: 16000,
            channels: 1,
            language: "zh".into(),
        }));
        events.extend(worker.handle(SpeechRequest::Audio {
            session_id: 1,
            pcm_s16le_b64: encode_fixture_pcm(secs),
        }));
        if dictation_result(&events)?.is_none() {
            events.extend(worker.handle(SpeechRequest::Stop { session_id: 1 }));
        }
        let text = dictation_result(&events)?.ok_or("missing final result")?;
        let out =
            json!({"session_id": 1, "text": text, "events": to_value(&events), "daemon": false});
        ctx.out(out, || {
            format!("{text}\n(note: daemon not running; used local fixture backend)")
        });
        Ok(0)
    }
}

fn encode_fixture_pcm(seconds: u64) -> String {
    let samples = vec![1200i16; 16000 * seconds.max(1) as usize];
    encode_pcm(&samples)
}

fn cmd_transcribe(ctx: &Ctx, wav: &Path, srt: Option<&Path>) -> Result<i32, String> {
    let reply = std::env::var("CYIME_FIXTURE_TEXT")
        .ok()
        .filter(|s| !s.is_empty());
    let mut backend = crate::host::select_speech_backend(false, reply.as_deref());
    let config = cyime_config::ConfigStore::new(ctx.paths.clone()).load();
    let model_dir = crate::host::resolve_speech_model_dir(&ctx.paths, &config.speech)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| config.speech.model_dir.clone());
    cyime_media_speech::AsrBackend::load(
        &mut backend,
        &cyime_protocol::SpeechModelConfig {
            model_dir,
            language: config.speech.language.clone(),
            punctuation: config.speech.punctuation,
            vad: config.speech.vad,
        },
    )
    .map_err(|e| format!("load speech model: {e}"))?;
    let transcript = cyime_media_speech::transcribe_file(wav, &mut backend)
        .map_err(|e| format!("transcribe {}: {e}", wav.display()))?;
    if let Some(srt) = srt {
        transcript
            .write_srt(srt)
            .map_err(|e| format!("write srt {}: {e}", srt.display()))?;
    }
    let out = to_value(&transcript);
    ctx.out(out, || {
        format!("[{}]\n{}", transcript.engine, transcript.text)
    });
    Ok(0)
}

fn cmd_audit(ctx: &Ctx) -> Result<i32, String> {
    let report = json!({
        "platform": "linux",
        "migrated": [
            "protocol", "core", "config", "ipc", "models", "backup",
            "media-speech", "rime-sys", "cli"
        ],
        "excluded_features": [
            "t9", "glide", "ocr", "handwriting", "speaker_diarization", "caption", // audit-allow: excluded feature report
            "soft_keyboard", "cloud_sync", "sms_verification" // audit-allow: excluded feature report
        ],
        "offline": ctx.offline,
    });
    let text = |v: &Value| -> String {
        let mut lines = vec!["migrated crates:".to_string()];
        if let Some(arr) = v["migrated"].as_array() {
            for item in arr {
                lines.push(format!("  - {}", item.as_str().unwrap_or("")));
            }
        }
        lines.join("\n")
    };
    let t = text(&report);
    ctx.out(report, || t);
    Ok(0)
}
