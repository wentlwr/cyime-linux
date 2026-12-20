# symbols.tsv 生成

`crates/cyime-core/resources/symbols.tsv` 由 `scripts/gen-symbol-data.py` 从相邻的 CyIME Android 工程数据生成：

- `CyIME/app/src/main/java/com/kingzcheung/xime/data/SymbolData.kt`
- `CyIME/app/src/main/java/com/kingzcheung/xime/data/EmojiData.kt`
- `CyIME/app/src/main/java/com/kingzcheung/xime/data/KaomojiData.kt`
- `CyIME/app/src/main/java/com/kingzcheung/xime/service/EmailSuffixes.kt`（`emailSuffixes` 分类的域名列表）

重新生成（可在任意目录运行）：

```sh
python3 scripts/gen-symbol-data.py

# 或指定源文件/输出路径
python3 scripts/gen-symbol-data.py SYMBOL_DATA.kt EMOJI_DATA.kt KAOMOJI_DATA.kt EMAIL_SUFFIXES.kt OUTPUT.tsv

# 或只覆盖输出路径
python3 scripts/gen-symbol-data.py -o crates/cyime-core/resources/symbols.tsv
```

格式：UTF-8、`\n` 换行、制表符分隔 5 列，首行 `# cyime symbols v1`。

```text
category_id<TAB>category_title<TAB>category_keywords<TAB>symbol_text<TAB>symbol_keywords
```

- 数据行按分类分组，分类内保持源顺序；分类内相同 `symbol_text` 去重（保留首个）。
- 含 tab/CR/LF 的条目会被跳过；空关键字列合法。
- `category_keywords` 与 `symbol_keywords` 均为逗号分隔的小写 ASCII token。
  `symbol_keywords` 来自人工别名、Unicode 字符名派生词与词形变体；颜文字行直接复用分类关键字。
- `commonSymbols` 是脚本内置的常用符号分类，排在第一位。
- 输出确定性：同一组输入产生逐字节一致的文件。
