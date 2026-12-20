# CyIME Linux 备份格式与兼容性说明

本文档描述 `cyime-backup`（crate `crates/cyime-backup`）实现的两种备份：**完整备份 ZIP**（`FullBackup`）与**便携备份 JSON**（`PortableBackup`，即 `cyime-portable`），并记录与 Android 版 `BackupManager.kt` 的兼容点和差异。机器可读约束见同目录的 `portable-backup.schema.json` 与 `model-catalog.schema.json`。

所有 XDG 路径都来自 `cyime_protocol::XdgPaths`：

| 逻辑位置 | 路径 |
| --- | --- |
| 设置 | `<config>/cyime/config.toml` |
| Rime 用户目录 | `<data>/cyime/rime/` |
| Rime userdb 兼容元数据 | `<data>/cyime/rime/userdb.json`（Linux 本地文件，不出现在 Rime 功能中） |
| 语音听写配置 | `<data>/cyime/speech_tuning/` |
| 用户词库 | `<data>/cyime/user_dict.json` |
| 备份目录 / 安全副本 | `<data>/cyime/backups/` |
| 状态目录 / 旧键盘记录 | `<state>/cyime/`，记录文件 `portable-legacy.json` |

插件与剪贴板功能已移除：旧的 `<config>/cyime/plugins.toml`、`<data>/cyime/clipboard/`、`<data>/cyime/plugins/` 不再属于备份范围，也不再被读取或写入。

## 1. 完整备份 ZIP（FullBackup）

`BackupManager::create_full(scope, dest)`、`verify(archive)`、`restore(archive, dry_run, mode)` 对应 `full.rs` 的 `create_full_backup` / `verify_archive` / `restore_full_backup`。ZIP 采用 Deflate，归档文件权限 `0600`，先写入目标目录下的临时文件再原子 `rename`；中间目录权限 `0700`，解包文件权限 `0600`。

### 1.1 ZIP 布局

```
_xime_backup/manifest.json            清单（格式版本、时间、文件清单与 sha256…）
_xime_backup/settings.json            设置快照（TOML 无损包装为 JSON）
_xime_backup/speech_tuning/<相对路径> 语音听写个性化文件（热词等，绝不含声纹/音频）
_xime_backup/userdb.json              userdb 兼容信息（Rime 作用域时存在，亦写入 manifest.userdb）
<rime 相对路径>                       Rime 用户目录内容（custom.yaml、*.userdb/*、custom_phrase*.txt 等）
```

- **作用域** `BackupScope`：`All`（默认，除模型外全部）、`Settings`、`RimeUser`、`SpeechConfig`；`Models` 不进入完整备份（可由模型目录重装），调用会返回 `UnsupportedScope` 错误。
- `All` 包含：设置、语音配置、Rime 用户目录（含 userdb）。`Settings` 只含 `settings.json`。`RimeUser` 只含 Rime 根目录文件与 userdb 元数据。`SpeechConfig` 只含语音听写配置。
- 插件与剪贴板不再生成任何条目。读取旧归档时，`_xime_backup/clipboard.json`、`_xime_backup/plugins.json`、`_xime_backup/plugins/*` 不写入目标，按「旧功能条目」跳过并记入 `skipped_files` 与 `conflicts`，不报错。
- 采集 Rime 目录时跳过 `*.userdb` 内的 `LOCK`、`LOG`、`LOG.old`（Android 同样不备份这些临时文件）。
- 旧的手机键盘布局/滑行等配置不从 Linux 配置导出。若 Rime 根目录出现 `.cyime-keys.json` 或 `cyime-keys.json`，恢复时只记录到 `legacy`（见 §2.4），不应用。

### 1.2 manifest.json 字段

`FullManifest`（`full.rs`）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `app` | string | 固定 `"CyIME"`，恢复时校验 |
| `format` | integer | 完整备份格式版本，当前 `2`（支持读取 `1..=2`） |
| `cyime_version` | string | 生成备份的 CyIME 版本（`BackupManager::version()`） |
| `versionName` | string | 同版本名（Android 字段名，序列化时同时存在以兼容） |
| `created_at` | string | 创建时间（RFC 3339） |
| `createdAt` | integer | 创建时间（Unix 毫秒；Android 用字段） |
| `personalData` | bool | 是否含个人数据，恒 `true` |
| `scope` / `scopes` | string / string[] | 作用域名及展开后的组成（`settings`,`rime_user`,`speech_config`） |
| `files` | array | **桌面扩展**：每个 payload 条目的 `{path, bytes, sha256}`，不含 manifest 自身，用于逐文件完整性校验 |
| `userdb` | object? | userdb 兼容信息：`{engine, format_version, min_compatible, schemas}` |

`files[].path` 使用 ZIP 内相对 POSIX 路径；`sha256` 为 64 位小写十六进制。清单自身不列入 `files`。

Android v2 的 manifest 没有 `files` 列表与 `scope/cyime_version` 等字段。`verify` 对 `files` 缺失的旧/Android 归档只做结构校验（版本、路径安全、条数/大小/压缩比），`checked_files` 等于非 manifest 条目数；对带 `files` 的归档则逐项校验大小与 sha256，并报告缺失、多余、大小不符、sha256 不符。

### 1.3 校验与恢复流程

1. **verify**：结构检查（ZIP 可读、非符号链接、路径安全、无重复条目、条目数 ≤ 4096、单条 ≤ 128 MiB、总解压 ≤ 256 MiB、压缩比 ≤ 200、manifest 存在且 `app == "CyIME"`、格式版本 1..=2），再按 `files` 逐文件校验 sha256/大小并核对缺失与多余条目。返回 `VerifyReport{ok, manifest_version, checked_files, problems}`。
2. **restore** 先调用 verify，`!ok` 时返回 `InvalidArchive`；然后解压到状态目录下的隔离临时目录（不直接写目标），同样执行路径/符号链接/大小/条数/压缩比防护。
3. userdb 兼容性：读取本地 `rime/userdb.json` 与归档 manifest（或 `_xime_backup/userdb.json`）。出现以下情况在 `RestoreReport.conflicts` 记录 `userdb: …`，并跳过归档中所有 `*.userdb` 相关条目，不盲目覆盖：归档 `format_version` 高于支持的格式版本或高于本地版本；归档 `min_compatible` 高于本地版本；双方 `schemas` 均非空且无交集。其余 Rime 文件仍按模式处理。
4. 路由规则：`_xime_backup/settings.json` → 设置；`_xime_backup/speech_tuning/*` → 语音配置；旧的插件/剪贴板条目 `_xime_backup/plugins.json`、`_xime_backup/clipboard.json`、`_xime_backup/plugins/*` → 跳过并记入 `skipped_files` 与 `conflicts`（`plugin/clipboard backup entry is no longer supported`）；其余 `_xime_backup/*`（含 `userdb.json` 与 Android 的 `prefs/`、`files/`、`cells/`、`typing_stats.txt`、`plugins.xml` 等）→ 跳过并记入 `skipped_files`；Rime 根文件 → `rime_user_dir`；`.cyime-keys.json` → 仅记录 `legacy`。
5. **冲突模式** `ConflictMode`：
   - `Merge`（默认）：缺失的 Rime/语音文件写入；已存在则保留并记 `skipped_files` + `conflicts`。设置做递归 TOML 合并（归档值优先，保留本地独有键）。
   - `Replace`：以上文件与设置直接被归档内容覆盖（userdb 冲突条目除外）。
   - `SettingsOnly`：只应用设置，跳过 Rime、语音配置、legacy 以及所有旧插件/剪贴板条目；其余条目记入 `skipped_files`。
   - 设置若为 Android SharedPreferences 风格 JSON（无法无损转为桌面 `config.toml`），记冲突并跳过。
   - 目标路径为符号链接时跳过并记冲突。
6. **dry_run**：完成 verify、解压到临时目录、计划与冲突计算，但不写任何目标文件，也不生成安全备份；`restored_files` 为计划应用条目，`conflicts` 列出已存在/不兼容项。
7. 非 dry_run 且存在待写条目时，先调用 `create_full(All)` 在 `<data>/cyime/backups/pre-restore-<毫秒>.zip` 生成当前数据安全副本，再逐项写入（`0600`）。
8. 设置格式：`{ "format": "cyime-linux-settings-v1", "toml": "<原文>" }`，恢复时原样取出 TOML。也接受普通 JSON 对象，转成 TOML 后应用。

### 1.4 与 Android BackupManager.kt 的兼容性和差异

兼容：

- ZIP 内 `_xime_backup/manifest.json`、`settings.json`、`prefs/`、`files/`、`cells/`、`typing_stats.txt` 的命名沿用 Android v2；Rime 文件位于 ZIP 根目录，userdb 按 `*.userdb/` 目录布局存放。Android 生成的无 `files` 清单归档可被 `verify` 结构校验；其中旧的 `_xime_backup/clipboard.json`、`_xime_backup/plugins.json` 与 `_xime_backup/plugins/*` 条目在恢复时跳过并记入 `skipped_files` 与 `conflicts`（不报错）。

差异 / 未决项：

- **不导出手机专属数据**：Android 的 `prefs/`（SharedPreferences）、语音输入/键盘/滑行/OCR 等偏好、`typing_stats.txt`、`cells/`、`files/` 不在 Linux 完整备份中生成；恢复 Android 归档时这些条目会被跳过（不报错），`settings.json` 若为 SharedPreferences 结构会跳过并在冲突中说明。手机键盘布局记录只以 `.cyime-keys.json` 形式识别为 legacy。
- **SHA-256 清单**：Android 清单无逐文件哈希，Linux 在 manifest 增加 `files[]`（含 path/bytes/sha256）、`scope/scopes`、`cyime_version`、`createdat` 等字段；Android 端按未知字段忽略即可，但尚未在 Android 实机验证其严格反序列化设置。
- **插件与剪贴板已移除**：Linux 不再生成 `_xime_backup/plugins.json`、`_xime_backup/plugins/*`、`_xime_backup/clipboard.json`，也不再写入 `plugins.toml` 或 `clipboard/clipboard.json`；Android 旧归档中的 `plugin_configs/`、`plugins.xml`、`plugins/` 以及上述条目在恢复时跳过并记入 `skipped_files`（未识别条目）或 `conflicts`（旧功能条目）。
- **userdb 兼容策略是 Linux 侧新增**：Android 原实现无版本/schema 冲突检查；Linux 以 `<rime>/userdb.json`（及归档 `_xime_backup/userdb.json`）记录 `engine/format_version/min_compatible/schemas`，不兼容时不覆盖 userdb 数据。
- 备份不含模型文件（`BackupScope::Models` 被拒绝），模型由 `cyime-models` 目录重装。
- 限制：条目数上限 4096、单条 128 MiB、总解压 256 MiB、压缩比 200，超出即校验失败；拒绝绝对路径、`..`、反斜杠、NUL、符号链接和重复条目。

## 2. 便携备份（PortableBackup / `cyime-portable`）

`BackupManager::create_portable(&data)`（序列化）、`export_portable()`（从当前数据生成结构）、`import_portable(bytes, mode)`。模式为 JSON，schema 见 `protocol/portable-backup.schema.json`。

### 2.1 顶层结构

```json
{
  "kind": "cyime-portable",
  "schema": 1,
  "source": "cyime-linux",
  "cyime_version": "1.16.12",
  "created_at": "2026-12-18T00:00:00+00:00",
  "settings":   { "format": "cyime-linux-settings-v1", "toml": "…" },
  "speech_tuning": { "hotwords": ["…"] },
  "user_dict":  { "entries": [ ] },
  "legacy":     { "cyime_keys": { }, "ignored": ["keyboard_layout", "…"] },
  "未知字段":     { }
}
```

- `kind` 必须为 `cyime-portable`；`schema` 当前 1（也接受 Android 导出中的 `schemaVersion` 别名、`createdAt`/`cyimeVersion` 别名）。
- 顶层与 `legacy` 等对象使用 `#[serde(flatten)]` 的 `BTreeMap<String, Value>` 保存**所有未知字段**；序列化往返（parse → to_bytes → parse）不丢字段、不重排语义。
- `settings` 优先使用 TOML 包装（`format` + `toml`），也接受普通 JSON 对象（转换为 TOML）。`speech_tuning`/`user_dict` 为 JSON 对象，按各自目标文件写入。
- 导出时从当前数据快照生成：`config.toml`、`speech_tuning/speech_tuning.json`、`user_dict.json`，以及曾导入的 legacy 记录；不存在的项目省略。
- 旧备份里的顶层 `clipboard`、`plugins`、`plugins_config` 不再被解释：它们作为未知字段在 JSON 往返中保留，导入时记入 `skipped_files`（`unknown:clipboard`、`unknown:plugins`、`unknown:plugins_config`），不写入任何文件。

### 2.2 导入映射与模式

| 区段 | 目标位置 | Merge | Replace | SettingsOnly |
| --- | --- | --- | --- | --- |
| `settings` | `config/cyime/config.toml` | 与现有 TOML 递归合并（归档优先） | 覆盖写入 | 应用（合并/覆盖同 Replace） |
| `speech_tuning` | `data/cyime/speech_tuning/speech_tuning.json` | 已存在则跳过并记冲突 | 覆盖 | 跳过 |
| `user_dict` | `data/cyime/user_dict.json` | 已存在则跳过并记冲突 | 覆盖 | 跳过 |
| `legacy` | `<state>/cyime/portable-legacy.json` | 记录，不应用 | 记录，不应用 | 记录，不应用 |
| 未知顶层字段（含旧 `clipboard`/`plugins`/`plugins_config`） | 不写入磁盘 | 记入 `skipped_files`（`unknown:<key>`） | 同左 | 同左 |

- 非 dry_run 的 `import_portable` 在有实际写入时先调用 `create_full(All)` 在 `<data>/cyime/backups/pre-portable-<毫秒>.zip` 生成安全副本。
- 目标已存在且被覆盖/合并前会记录 `restored_files` / `skipped_files` / `conflicts`（`RestoreReport`）。

### 2.3 旧 `.cyime-keys.json` 兼容

- 仅读取，不再导出。`import_portable` 收到 `kind` 不是 `cyime-portable` 的 JSON 对象（即旧 `.cyime-keys.json`）时，解析成 `LegacyKeysImport`：原样保留 `cyime_keys`，`ignored` 固定包含手机键盘专属项 `keyboard_layout`、`key_geometry`、`key_sizes`、`gesture_typing`、`glide_typing`、`letter_swipe`、`long_press_hints`、`vibrate_on_key`、`key_sound`、`t9_layout`，并追加来源文件每个顶层键 `field:<key>`。结果写入 `<state>/cyime/portable-legacy.json`，桌面设置与 Rime 数据不变；报告 `restored_files` 含 `legacy/cyime-keys.json (recorded as ignored legacy data)`，`skipped_files` 列出 ignored 项。
- 完整备份 ZIP 中出现 `.cyime-keys.json`/`cyime-keys.json` 时同样只记录为 legacy 并跳过。
- 之后 `export_portable()` 会把这条 legacy 记录带入新的 `cyime-portable` 备份的 `legacy` 区（仍不是 `.cyime-keys.json` 文件）。

## 3. 错误与测试

- 错误类型 `BackupError`：`Io`、`InvalidArchive`、`UnsupportedFormat`、`UnsafeEntry`、`CorruptEntry{path, reason}`、`TooManyEntries`、`TooLarge`、`CompressionRatio`、`MissingManifest`、`MissingEntry`、`InvalidManifest`、`UnsupportedPortable`、`UnsupportedScope`、`NotFound`。
- 集成测试位于 `crates/cyime-backup/tests/backup_tests.rs`，覆盖：完整备份创建-校验-恢复往返与安全副本；dry_run 无副作用；Merge/Replace/SettingsOnly；路径穿越/绝对路径/符号链接/损坏/缺失/多余条目与格式版本；旧归档中插件/剪贴板条目被忽略并记录 skipped/conflict；portable 未知字段往返与三模式导入；`.cyime-keys.json` 只读导入；userdb 版本与 schema 不兼容冲突；受限作用域与 `Models` 拒绝。
- 未决项：Android BackupManager 端对扩展 manifest 字段的严格解析未在 Android 实机验证；语音配置的具体子文件结构以各模块后续定稿为准（备份层按目录原样打包）；Rime userdb 的 `format_version` 由桌面端 `userdb.json` 维护，尚无自动生成工具。
