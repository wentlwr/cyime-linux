# sherpa-onnx runtime (v2.0.3, linux-x64, CPU, no-tts)

- `lib/libsherpa-onnx-c-api.so`
- `lib/libonnxruntime.so` (ONNX Runtime 1.28.2)

来源：本机 fcitx5-vinput 2.5.0 附带的 sherpa-onnx v2.0.3 运行时，配合 v2.0.3 C API 头文件
（https://github.com/k2-fsa/sherpa-onnx/tree/v2.0.3/sherpa-onnx/c-api/c-api.h）。
该版本支持 vinput 的 X-ASR Zipformer2 zh-en-punct int8 transducer 模型，同时兼容 SenseVoice 模型。

`cyime-media-speech/build.rs` 在启用 `sherpa` 特性时默认使用本目录，运行时通过
`$ORIGIN/../lib/cyime` rpath（安装布局 `/usr/bin/cyime` → `/usr/lib/cyime`）查找。
