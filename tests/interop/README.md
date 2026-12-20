# 互操作夹具（tests/interop）

## 文件

| 文件 | 说明 |
|------|------|
| `portable-backup.sample.json` | 合法的 `cyime-portable` v1 备份样例（符合 `protocol/portable-backup.schema.json`） |
| `verify.sh` | 端到端校验脚本（隔离 `CYIME_HOME`） |

## portable 备份样例

顶层字段：`kind: "cyime-portable"`、`schema: 1`、`source`、`cyime_version`、`created_at`、`settings`（TOML 包装 `{format:"cyime-linux-settings-v1", toml:"..."}`）、`speech_tuning`（热词）、`user_dict`（用户词典）、`legacy`（旧 `.cyime-keys.json` 只读记录，恢复时跳过并记录到 `state/cyime/portable-legacy.json`）。

样例设置：`schema = "rime_ice"`、`page_size = 9`、`[candidate] page_size = 9, digits_select = false`。

## 校验

```bash
bash tests/interop/verify.sh
```

脚本会（在临时 `CYIME_HOME` 中）：

1. 构建 `cyime`（`cargo build -p cyime-cli --bin cyime`，仅当 `$CARGO_TARGET_DIR/debug/cyime` 不存在）。
2. `cyime --offline backup verify tests/interop/portable-backup.sample.json` 校验 schema 与内容。
3. 用 `backup restore --mode merge` 恢复，确认 `config/cyime/config.toml` 含 `schema = "rime_ice"` 与 `page_size = 9`，且 `speech_tuning/speech_tuning.json`、`user_dict.json` 已写入。

不带 `--offline` 时 CLI 可能尝试联网刷新，测试中一律使用 `--offline`。
