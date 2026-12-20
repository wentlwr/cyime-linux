# 媒体测试夹具（tests/media）

给 `cyime-media-speech`（WAV 解析、听写/转写管线）与将来 QML 语音界面的 smoke 测试使用的确定性音频夹具。全部由标准库脚本生成，无第三方依赖。

## 文件

| 文件 | 时长 | 内容 |
|------|-----:|------|
| `speech-fixture.wav` | 1.5 s | 0.25 s 静音 + 1.0 s 双音（440 Hz + 880 Hz，幅度 -6 dBFS 合成）+ 0.25 s 静音 |
| `silence-1s.wav` | 1.0 s | 纯数字静音 |
| `tone-440hz-1s.wav` | 1.0 s | 440 Hz 单音正弦波 |

全部为 **16000 Hz / 16-bit signed PCM / 单声道 / 小端**。

## 重新生成

```bash
python3 tests/media/generate_wav.py
```

脚本输出是确定性的（不依赖时间、随机数），重新生成会得到逐字节相同的文件。修改参数时请同步更新本表。

## 用途与示例

- `cyime-media-speech` 单元测试读取这些 WAV 验证 header 解析、采样率/位深校验、重采样与分段。
- 手动冒烟：
  ```bash
  cargo run -p cyime-cli -- --offline speech transcribe tests/media/speech-fixture.wav --srt
  cargo run -p cyime-cli -- --offline dictate --seconds 1
  ```
  两者在离线或缺少模型/麦克风时应给出明确错误或占位结果，不崩溃。
- 这些夹具是合成音频，不包含人声；语音转写模型不在仓库内，测试只验证管线与错误处理。
