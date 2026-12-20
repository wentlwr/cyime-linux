# cyime-cli

CyIME Linux 的命令行与守护进程宿主：`cyime` 二进制 + `cyime_cli` 库。

- `src/host.rs`：`EngineHost` 实现 `cyime_ipc::ControlHandler`，持有 `Engine`、`ConfigStore`、`XdgPaths`、`ModelManager`、`BackupManager`、`SpeechWorker<HostSpeechBackend>`、`Arc<AtomicBool>` shutdown 标志与听写事件队列。
- `src/daemon.rs`：`run_daemon(paths, opts)` —— 目录准备、`flock` 单实例锁（`paths.lock_file()`）、清理陈旧 socket（`ControlServer::bind` 内置）、`ControlServer` 控制面、pid 文件、SIGINT/SIGTERM 优雅退出并清理 socket/pid、`--detach` 双 fork 后台运行。
- `src/cli.rs` + `src/main.rs`：clap 子命令。
- `tests/daemon.rs`：进程内控制面测试 + 真实 `cyime daemon` 子进程端到端测试（离线、无显示/网络）。

## 构建与测试

```bash
CARGO_TARGET_DIR=.../target-work/cli cargo test -p cyime-cli
```

## 全局选项

`--json`、`--socket PATH`、`--offline` 可在子命令前或后使用；环境变量 `CYIME_HOME`（全部 XDG 目录的根）、`CYIME_OFFLINE=1`、`CYIME_FIXTURE_TEXT`（听写/转写 fixture 回复）、`CYIME_MODEL_CATALOG`（模型目录文件路径）。

`--json` 约定：成功时 stdout 是**直接 JSON**（无信封）；失败时退出码非 0，stdout 为 `{"ok":false,"error":"..."}`。文本模式下失败写到 stderr。

## 子命令

| 命令 | 说明 |
| --- | --- |
| `daemon [--foreground\|--detach] [--offline]` | 启动控制守护进程；默认前台，`--socket` 可改控制 socket。 |
| `ping` | 控制面 Ping → `{version,protocol_version,rime_ready,uptime_ms}`。 |
| `status` | 守护进程状态；未运行时输出 `{running:false,...}` 且退出码 0。 |
| `stats` | 引擎统计（经 `GetStats`）。 |
| `diagnose` | socket/daemon/配置/目录/模型目录/rime/fcitx5/权限检查，带 `checks` 列表。 |
| `deploy check` | 调用 `packaging/check-layout.sh --source`，否则检查 bin/share/systemd。 |
| `event [--follow]` | 轮询快照输出事件行；`--follow` 持续每 300ms 检查 revision。 |
| `config get [path]` | 无 path 输出完整 Config；有 path 输出该 dotted 路径值（`keymap.next_page`、`candidate.page_size` 等）。守护进程不在时读本地配置。 |
| `config set <path> <value>` | `<value>` 先按 JSON 解析，失败按字符串；有 daemon 走 `PatchConfig`，否则本地 `ConfigStore::patch` 写入；输出 `{path,value,daemon}`。 |
| `config search <query>` | 本地 `SettingsCatalog::search`，离线可用。 |
| `config reset` | 重置为默认配置（有 daemon 走 `SetConfig`，否则本地保存）。 |
| `schema list` / `schema set <id>` | 方案列表（无 daemon 时本地 Engine 探测）/ 经 `SetSchema` 切换（必须 daemon）。 |
| `golden run [--dir tests/corpus]` | `cyime_replay::run_corpus` + 内置词库引擎；有失败时退出码 1。 |
| `backup create --portable <out.json>` / `--full <out.zip>`（也可 `--portable/--full [--dest PATH] [--scope all\|settings\|rime-user\|speech-config\|models]`） | 便携 JSON 或完整 ZIP 备份（无值时写到 `backups_dir` 带时间戳）。 |
| `backup verify <file>` | 完整 ZIP 校验或便携 JSON 校验。 |
| `backup restore <file> [--mode merge\|replace\|settings-only] [--dry-run]` | 恢复（便携 JSON 与 ZIP 均支持；JSON 的 dry-run 只验证可解析性）。 |
| `models list\|install <id>\|install-from <id> <dir>\|verify <id>\|uninstall <id>\|rollback <id>\|activate <id>` | 本地 `ModelManager`；在线需网络，`--offline`/`CYIME_OFFLINE=1`/`offline` feature 时用 `LocalFileDownloader` 并禁止下载。`speech-vinput-xasr` 随安装包内置（`bundled`），无需下载且不可卸载；安装、回滚、切换语音模型会写入 `speech.model_dir` 并通知 daemon 热重载，`activate` 可在已安装/内置语音模型间切换，`list` 的 `active` 标识当前使用项。 |
| `dictate [--seconds N] [--fixture-text TEXT]` | 有 daemon 走控制面 `DictationStart/Chunk/Stop/Poll`（daemon 内 Fixture 后端，`CYIME_FIXTURE_TEXT` 可设回复）；否则本地 `SpeechWorker<FixtureBackend>`，`--fixture-text` 指定文本。 |
| `speech transcribe <wav> [--srt out.srt]` | `cyime_media_speech::transcribe_file` + FixtureBackend；启用 `sherpa` feature（转发到 `cyime-media-speech/sherpa`）才走真实识别。 |
| `audit` | 输出已迁移组件与排除能力清单。 |

## 控制面覆盖（EngineHost::handle）

`Ping`、`GetCapabilities`、`GetConfig`、`SetConfig`、`PatchConfig`、`ListSchemas`、`SetSchema`、`GetStats`、`GetSnapshot`、`SendCommand`（`engine.apply`）、`Deactivate`、`ReloadConfig`、`BackupCreate`、`BackupVerify`、`BackupRestore`（Merge 模式）、`DictationStart/Chunk/Stop/Cancel/Poll`、`Shutdown`（置位 shutdown 标志，daemon 主循环 100ms 内退出）。

## 与各组件的连接

- `cyime-ipc`：`ControlClient` / `ControlServer` / `ControlHandler`。
- `cyime-core`：`Engine::with_dicts`、`apply`、`update_config`、`set_schema`。
- `cyime-config`：`ConfigStore::load/save/patch/load_warnings`、`SettingsCatalog`、`catalog::json_path`。
- `cyime-models`：`ModelManager`、`HttpDownloader`/`LocalFileDownloader`、`ModelCatalog::load`（目录查找顺序：`CYIME_MODEL_CATALOG` → 可执行文件相对路径 `../share/cyime/models` 等 → `data/models/catalog.json` → `system_models_dir/catalog.json` → 用户 models 目录）。内置模型目录相对于 catalog 所在目录按 `<id>/<version>` 解析，catalog 所在目录优先于其他内置模型搜索根。
- `cyime-backup`：`BackupManager`（`ConflictMode`）。
- `cyime-media-speech`：`SpeechWorker<HostSpeechBackend>`、`transcribe_file`、`Transcript::write_srt`。
- `cyime-replay`：`run_corpus` / `config_from_case`。

## 符号输入

内置符号/表情面板由 `keymap.toggle_symbol_panel` 控制（默认 `Ctrl+\``，即 ``"ctrl+`"``），`config get keymap.toggle_symbol_panel` / `config set keymap.toggle_symbol_panel '["ctrl+`"]'` 可查看或修改；`emoji_enabled` 决定符号面板是否包含表情。全角/半角等模式通过 `toggle_mode` 命令切换。

## 已知偏差

- `cyime-models` 没有 `offline` feature，因此本 crate 的 `offline` feature 只做默认策略标记，实际离线判定为 `--offline || CYIME_OFFLINE || cfg!(feature="offline")` 传给 `ModelManager::new(..., offline)`。
- `cyime-rime-sys` 当前为占位（无 `librime` feature），暂未定义 `librime` Cargo feature；`diagnose` 中 `rime.compiled` 恒为 false。
- `ControlRequest::BackupRestore` 没有 `mode` 字段，经控制面恢复固定为 Merge；CLI 本地恢复支持 `--mode`/`--dry-run`。
- clap 固定为 `=4.5.23`（工具链 1.83 无法解析 4.6.x/edition2024 依赖）。
