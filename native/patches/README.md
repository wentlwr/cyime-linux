# native/patches

本目录记录可选的 librime 补丁说明。当前交付**不依赖任何 librime 补丁**：桌面端方案
v3.2 只保留 26 键全拼与双拼的整句重排，T9 九宫格布局重排与滑行均已删除。

## 当前链路不需要补丁

`native/cyime-native/librime/librime_ffi.cc` 只使用 librime 稳定 C API
（`rime_get_api()` 的 `setup/initialize/finalize`、`create_session/destroy_session`、
`process_key`、`get_commit/free_commit`、`get_context/free_context`、
`candidate_list_begin/next/end`、`select_schema`、`set_option`、`select_candidate`、
`delete_candidate`、`clear_composition`）。上游固定 tag（默认 `1.11.2`，见
`scripts/build-librime.sh`）即可构建 `--features librime`。

整句重排由 `cyime-core` 在拿到后端候选后调用 `NativeRescorer`
（`crates/cyime-rime-sys/src/rescore.rs`）完成：读取 `t9_ngram.lm`（CYT9NGR2 /
CYT9NGR3）或 `t9_rerank.vocab` 打分并稳定重排；模型缺失时为确定性 no-op 保序。
该流程对全拼/双拼生效，schema 名以 `t9` 开头或含 bopomofo/zhuyin 时跳过。

## 可选：把整句重排下沉到 librime 内部（sentence rescore 接口补丁）

Android 版在 librime 的 `script_translator` 内部调用重排模型（见原仓库
`jni/cyime_rime/t9_sentence_rescore.*`），以减少跨 JNI 的候选往返。桌面端不需要
此路径；如果以后要把重排移入 librime，可基于上游 tag 打如下思路的补丁（放本目录，
命名 `0001-sentence-rescore-hook.patch`）：

1. 在 `src/rime/gear/script_translator.cc` 的整句翻译出口
   （`ScriptTranslator::Query` 汇总 sentence 候选处）预留可配置的 rescorer 钩子，
   读取环境变量/schema 配置 `cyime/sentence_rescore_model`；未配置时保持原序。
2. 钩子输入：原始输入、候选文本列表；输出：重排后的索引顺序。打分函数可直接复用
   `t9_ngram.lm` 的 CYT9NGR2/CYT9NGR3 格式与 `ln P(text)` 定义（需与
   `native/cyime-native/src/sentence_score.cc` 的数值完全一致）。
3. 只允许在 26 键全拼与双拼 schema 中启用；检测到 T9 布局 schema 直接跳过，
   不引入任何九宫格重排/滑行逻辑。
4. 若通过 `RimeApi` 暴露，追加函数指针必须放在 `RimeApi` 结构体末尾并提升
   `data_size` 校验，避免破坏 `CYIME_RIME_API_VERSION` 兼容（`librime_ffi.cc` 中
   `RIME_STRUCT` 初始化需同步）。

## 上游 fork 的其他改动（桌面端不采用）

原 Android 使用的 librime 分支（`ximeiorg/librime`）带有 T9 增量音节图缓存、
genuine 协议装饰型候选解包等提交。这些属于 T9 布局或 Android 专用行为，桌面端
方案 v3.2 已明确移除，故不打入桌面构建；`native/librime/` 子模块仅作为可选参考
源码树，可用 `CYIME_LIBRIME_SOURCE_DIR=native/librime scripts/build-librime.sh`
试构建（实验性，未作为默认路径验证）。

## 插件

`librime-lua`、`librime-octagram`、`librime-predict` 由 `scripts/build-librime.sh`
默认克隆到源码树 `plugins/` 参与构建（`SKIP_PLUGINS=1` 可跳过）。`sentence_score`
与 `NativeRescorer` 均不依赖这些插件运行时。
