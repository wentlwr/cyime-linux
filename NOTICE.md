# Third-party components

CyIME Linux itself is licensed under GPL-3.0-only (see `LICENSE`). The source tree
and binary releases include or build against the following third-party components.
Their own license texts remain in their subdirectories; this file is a summary, not a
replacement for them.

| Component | Location | License | Notes |
| --- | --- | --- | --- |
| librime | `native/librime` | BSD-3-Clause (`native/librime/LICENSE`) | RIME input method engine |
| librime-lua | `native/librime-lua` | BSD-3-Clause (`native/librime-lua/LICENSE`) | Lua plugin for librime |
| librime-octagram | `native/librime-octagram` | GPL-3.0 (`native/librime-octagram/LICENSE`) | N-gram grammar plugin |
| librime-predict | `native/librime-predict` | BSD-3-Clause (`native/librime-predict/LICENSE`) | Prediction plugin |
| snappy | `native/snappy` | BSD-3-Clause (`native/snappy/COPYING`) | Compression library |
| rime-system data | `data/rime-system-src` | Apache-2.0 (`data/rime-system-src/LICENSE`) | Bundled schema data |
| sherpa-onnx runtime | `third_party/sherpa-onnx/lib` | Apache-2.0 (upstream project) | v2.0.3 prebuilt shared libraries |
| ONNX Runtime | `third_party/sherpa-onnx/lib/libonnxruntime.so` | MIT (upstream project) | 1.28.2 runtime bundled with sherpa-onnx |
| Vinput X-ASR model | `data/models/speech-vinput-xasr` | License not bundled in this repository | Confirm upstream model license before redistribution |

The Vinput X-ASR model is bundled by default for offline speech input. Its upstream
license was not included in this tree; verify redistribution terms or remove the
model from public release artifacts if the upstream terms require it.
