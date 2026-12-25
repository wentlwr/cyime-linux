# Third-party components

## Upstream project and attribution

CyIME Linux is a Linux desktop port of [CyIME](https://github.com/Cyletix/CyIME) by
[Cyletix](https://github.com/Cyletix) (Android IME, GPL-3.0). The original project
README is at <https://github.com/Cyletix/CyIME/blob/main/README.md>; read it for the
original feature set and documentation. This port is based on CyIME's `main` branch at
commit `5f4d4b4ef` (internal version 1.16.12). CyIME itself has been developed
independently from [Xime](https://github.com/ximeiorg/Xime) (GPL-3.0) since 2026-09-21.
Thank you to Cyletix and all CyIME contributors for open-sourcing the project and for
the algorithms, dictionaries, model catalog and data this port builds upon.

CyIME Linux itself is licensed under GPL-3.0-only (see `LICENSE`). The source tree
and binary releases include or build against the following third-party components.
Where a component is bundled, its license text remains in the relevant directory;
this file is a summary, not a replacement for them.

| Component | Location | License | Notes |
| --- | --- | --- | --- |
| CyIME (Android upstream) | Ported source, not bundled in this tree | GPL-3.0 | Original project: <https://github.com/Cyletix/CyIME>; README: <https://github.com/Cyletix/CyIME/blob/main/README.md> |
| CyIME English word list | `crates/cyime-core/resources/english_words.txt` | GPL-3.0 | Frequency-ordered from upstream `app/src/main/assets/english.txt` at commit `5f4d4b4ef` |
| librime / plugins | Fetched at build time by `scripts/build-librime.sh`, not bundled | BSD-3-Clause / GPL-3.0 / BSD-3-Clause | Optional `librime` backend and its Lua/octagram/predict plugins |
| snappy | Fetched as a librime submodule, not bundled | BSD-3-Clause | Compression dependency of librime |
| rime-system data | Generated `crates/cyime-core/resources/wubi86_dict.tsv` | Apache-2.0 | Derived from rime-system `wubi86.dict.yaml` |
| rime-ice data | Generated `crates/cyime-core/resources/pinyin_dict.tsv` | GPL-3.0 | Derived from rime-ice pinyin dictionaries |
| sherpa-onnx runtime | `third_party/sherpa-onnx/lib` | Apache-2.0 (upstream project) | v2.0.3 Linux x86-64 CPU libraries from fcitx5-vinput 2.5.0, built without TTS ([C API](https://github.com/k2-fsa/sherpa-onnx/tree/v2.0.3/sherpa-onnx/c-api/c-api.h)) |
| ONNX Runtime | `third_party/sherpa-onnx/lib/libonnxruntime.so` | MIT (upstream project) | 1.28.2 runtime bundled with sherpa-onnx |
| Vinput X-ASR model | `data/models/speech-vinput-xasr` | License not bundled in this repository | Confirm upstream model license before redistribution |

The Vinput X-ASR model is bundled by default for offline speech input. Its upstream
license was not included in this tree; verify redistribution terms or remove the
model from public release artifacts if the upstream terms require it.
