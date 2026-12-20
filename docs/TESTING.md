# CyIME Linux 测试指南（TESTING）

本仓库的测试分为 6 层：Rust 单元/集成测试、金标语料回放、互操作与媒体夹具、daemon 冒烟、QML 组件加载、构建产物/打包布局校验。全部可在离线环境运行。

## 1. 环境准备

```bash
export PATH="$HOME/.cargo/bin:$PATH"          # 本机 rustup 工具链
export CARGO_TARGET_DIR="$PWD/target-work/verify"  # 推荐独立于 target/，避免与其它构建互相锁住
```

- `rust-toolchain.toml` 固定 Rust `1.83.0`（若本机 rustup 尚未安装该工具链，首次 `cargo` 调用会尝试同步；已有系统 cargo 的机器可设置 `RUSTUP_TOOLCHAIN` 选用现有工具链）。
- 所有测试不访问网络；CLI 测试统一加 `--offline`。
- Rust 工作区 11 个 crate（`Cargo.toml` 的 `members`）；`tests/golden-gen` 是独立 cargo 工程（`[workspace]` 空表，不属于根 workspace），使用自己的 `tests/golden-gen/Cargo.lock`。

## 2. 单元 / 集成测试（cargo test）

| crate | 覆盖范围 | 典型命令 |
|---|---|---|
| `cyime-protocol` | DTO 序列化、`UiCommand`/`KeyEvent`/`GoldenCase`、golden 空白归一化、IPC 帧、密钥遮蔽、便携备份 schema | `cargo test -p cyime-protocol` |
| `cyime-core` | `BuiltinBackend` 全拼/小鹤/自然码/五笔、Engine 状态机、候选/翻页/标点/按键映射、辅助码 `aux`、sentence editor、forget/undo、符号/表情面板（`symbols`）、统计、FFI | `cargo test -p cyime-core`；集成测试 `crates/cyime-core/tests/engine.rs`（~15 组场景）、`crates/cyime-core/tests/ffi.rs` |
| `cyime-config` | TOML 读写、迁移 v1→v2→v3、点路径 patch、169 条 `settings-map.json` 校验、`SettingsCatalog::search` | `cargo test -p cyime-config` |
| `cyime-backup` | portable JSON 往返与未知字段保留、完整 ZIP 备份/校验/恢复（路径穿越与大小上限）、冲突模式 | `cargo test -p cyime-backup` |
| `cyime-ipc` | 握手、帧编解码、socket 权限、限流、超时、SO_PEERCRED | `cargo test -p cyime-ipc` |
| `cyime-media-speech` | WAV 解码、分段/SRT、HoldToTalk 状态机、FixtureBackend、热词存储、worker 协议 | `cargo test -p cyime-media-speech` |
| `cyime-models` | 目录校验、安装/校验/回滚、离线模式、下载校验 | `cargo test -p cyime-models` |
| `cyime-cli` | 命令行解析、`EngineHost` 控制请求、daemon 生命周期、backup/models/speech 子命令 | `cargo test -p cyime-cli` |
| `cyime-replay` | `run_case` 逐字段比对、`load_corpus`、`config_from_case` | `cargo test -p cyime-replay` |
| `cyime-rime-sys` | `portable` 等价实现、FFI 构建（`librime` feature 需 `CYIME_LIBRIME_DIR`） | `cargo test -p cyime-rime-sys`（默认 feature） |

全量：

```bash
cargo test --workspace
```

未安装 librime / sherpa 时这些可选 feature 不参与默认测试；安装后可用 `--features` 追加。

## 3. 金标语料回放（Golden / parity）

- 语料：`tests/corpus/*.json`，共 8 个文件、44 个 case，覆盖 rime_ice 全拼、double_pinyin_flypy（小鹤）与自然码、wubi86、ascii_mode、标点、翻页/选择事件、键位自定义、sentence editor、辅助码面板、配置点路径等。录制与编辑规范见 `tests/corpus/README.md`。
- 回放器：`crates/cyime-replay`（`run_case` / `load_corpus` / `run_corpus` / `builtin_engine`），逐步比较 `preedit`、`candidates`、`comments`、`commit`、`aux`、`sentence`。
- 校验：
  ```bash
  bash scripts/check-corpus.sh            # 只读校验，等价于 (cd tests/golden-gen && cargo run -- check)
  cargo run -p xtask -- parity --strict   # 额外生成 target/parity-report.json；不通过时退出码非 0
  ```
- 重新录制/新增 case：
  ```bash
  cd tests/golden-gen
  CARGO_TARGET_DIR=../../target-work/corpus cargo run -- generate   # 重写 ../corpus/*.json
  cargo run -- probe                                                # 打印引擎真实输出辅助排查
  ```
  录制的 case 来源是 `tests/golden-gen/src/cases.rs`，不要手改 `expect` 输出。

## 4. 互操作与媒体夹具

| 夹具 | 内容 | 校验 |
|---|---|---|
| `tests/interop/portable-backup.sample.json` | 合法 `cyime-portable` v1 备份（settings TOML 包装、speech_tuning、user_dict、legacy） | `bash tests/interop/verify.sh`：临时 `CYIME_HOME` 下 `backup verify` + `backup restore --mode merge`，检查 `config.toml`、`speech_tuning/speech_tuning.json`、`user_dict.json` 已写入 |
| `tests/media/*.wav` | 16 kHz / 16-bit / mono 的合成 WAV（1.5 s 双音、1 s 静音、1 s 440 Hz） | `python3 tests/media/generate_wav.py`（确定性重现）；`cyime --offline speech transcribe tests/media/speech-fixture.wav --srt out.srt` 的 fixture 后端与 `cyime --offline --json dictate --seconds 1 --fixture-text "你好世界"` |

## 5. daemon 冒烟

```bash
bash scripts/smoke-daemon.sh
```

在临时 `CYIME_HOME` 中后台启动 `cyime --offline daemon`，轮询 `cyime --offline ping` 直到返回 `pong`，检查 `cyime --offline status` 报告 `daemon running`，发送 SIGTERM 并确认进程退出、状态变为 `daemon not running`，`trap` 清理临时目录。没有可用的 `cyime` 二进制时脚本会尝试 `cargo build -p cyime-cli --bin cyime`，构建失败则明确 SKIP（退出码 0）。

## 6. QML 组件与构建产物

- **QML**：`ui/qml/` 各组件（`CandidateBar`、`CandidateList`、`ExtendedPanel`、`DictationOverlay`、`Theme`）契约见 `ui/qml/README.md`，只依赖 `QtQuick`；已安装 Qt6 时可用
  ```bash
  QT_QPA_PLATFORM=offscreen qml6 ui/qml/CandidateBar.qml   # 或 qmlscene
  ```
  独立加载；`ui/tests/` 目录预留给 QML smoke 自动化（当前以目录实际内容为准）。控制中心工程：`cmake -S ui/control-center -B build/control-center && cmake --build build/control-center`（需要 Qt6 ≥ 6.5 QuickControls2）。
- **打包布局**：
  ```bash
  bash packaging/check-layout.sh --source           # 源码树应包含的文件
  DESTDIR=/tmp/cyime-stage bash packaging/check-layout.sh   # 安装暂存根（先运行 packaging/debian/install.sh）
  bash packaging/check-layout.sh --list             # 期望文件清单
  ```
- **发行形态**：`cargo run -p xtask -- dist --edition lite|full|offline` 生成 `target/dist/cyime-<edition>/`（themes、models、settings 与 `manifest.json` SHA-256 清单）；不构建的二进制/本机库会在输出中列为 optional artifacts。
- **范围审计**：`cargo run -p xtask -- audit-scope` 扫描 `crates/ addon/ ui/ data/ packaging/ scripts/ tests/ native/` 中禁止的移动端专属 token，命中即非零退出；豁免清单见 `crates/xtask/src/audit.rs`（`tests/corpus`、路径含 `/tests/`、含 `forbid` 的夹具名、`audit-allow` 注释行等）。
- **模型/设置映射**：`cargo run -p xtask -- settings-map --check`；`cargo run -p xtask -- bench` 输出 `target/bench.json`。

## 7. 一键验证

```bash
bash scripts/verify.sh
```

依次执行：`cargo test --workspace` → `xtask parity --strict` → `xtask audit-scope` → `scripts/check-corpus.sh` → `tests/interop/verify.sh` → `packaging/check-layout.sh --source` → `scripts/smoke-daemon.sh`。任一步失败即退出非 0；`CARGO_TARGET_DIR` 默认 `target-work/verify`。

## 8. 常见问题

| 现象 | 处理 |
|---|---|
| `cargo` 报错指向 `rust-toolchain.toml` 的 1.83.0 未安装/网络超时 | 已安装 rustup 时先装 1.83.0；离线机器可设 `RUSTUP_TOOLCHAIN=<已装版本>`；参考本机 `rustc --version` |
| 构建卡在 `Blocking waiting for file lock` | 多个并行构建共用同一 `CARGO_TARGET_DIR`；为当前任务设置独立的 `CARGO_TARGET_DIR` |
| `audit-scope` 失败 | 查看输出中命中的文件与行；真实遗留需清除，合法引用（如排除清单、迁移映射）在该行加 `audit-allow` 注释 |
| `parity` 失败 | 看 `target/parity-report.json` 中第一个不一致字段；若是有意行为变化，回到 `tests/golden-gen` 重新录制并审阅语料差异 |
| `backup restore` 提示忽略 `legacy` | 预期行为：旧 `.cyime-keys.json` 仅只读保留到 `state/cyime/portable-legacy.json` |
