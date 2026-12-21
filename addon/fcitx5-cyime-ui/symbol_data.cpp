#include "symbol_data.h"
#include "theme_config.h"

#include <QFile>
#include <QHash>
#include <QSet>
#include <QStringList>
#include <QtDebug>

namespace cyime_ui {
namespace {

struct Category {
    QString id;
    QString title;
    QStringList entries;
};

struct Section {
    QString id;
    QString title;
    QVariantList entries;
};

QVariantList toVariantList(const QStringList &entries) {
    QVariantList out;
    out.reserve(entries.size());
    for (const QString &entry : entries) {
        out.append(entry);
    }
    return out;
}

bool entryHasEmoji(const QString &text) {
    for (qsizetype i = 0; i < text.size(); ++i) {
        const QChar ch = text.at(i);
        char32_t cp = ch.unicode();
        if (ch.isHighSurrogate() && i + 1 < text.size() &&
            text.at(i + 1).isLowSurrogate()) {
            cp = QChar::surrogateToUcs4(ch, text.at(i + 1));
            ++i;
        }
        if (cp >= 0x1F000 || cp == 0xFE0F) {
            return true;
        }
    }
    return false;
}

bool parseConfigEmojiEnabled() {
    QFile file(configFilePath());
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text)) {
        return true;
    }
    const QStringList lines =
        QString::fromUtf8(file.readAll()).split(QLatin1Char('\n'));
    bool inTable = false;
    for (const QString &raw : lines) {
        const QString line = raw.trimmed();
        if (line.isEmpty() || line.startsWith(QLatin1Char('#'))) {
            continue;
        }
        if (line.startsWith(QLatin1Char('['))) {
            inTable = true;
            continue;
        }
        if (inTable) {
            continue;
        }
        const int eq = line.indexOf(QLatin1Char('='));
        if (eq <= 0) {
            continue;
        }
        if (line.left(eq).trimmed() != QStringLiteral("emoji_enabled")) {
            continue;
        }
        QString value = line.mid(eq + 1).trimmed();
        const int comment = value.indexOf(QLatin1Char('#'));
        if (comment >= 0) {
            value = value.left(comment).trimmed();
        }
        if (value == QStringLiteral("false")) {
            return false;
        }
        if (value == QStringLiteral("true")) {
            return true;
        }
    }
    return true;
}

} // namespace

QVariantList buildSymbolGroups(const QString &tsv, bool emojiEnabled) {
    QVector<Category> categories;
    QHash<QString, int> categoryIndex;
    for (const QString &rawLine : tsv.split(QLatin1Char('\n'))) {
        QString line = rawLine;
        if (line.endsWith(QLatin1Char('\r'))) {
            line.chop(1);
        }
        if (line.isEmpty() || line.startsWith(QLatin1Char('#'))) {
            continue;
        }
        const QStringList cols = line.split(QLatin1Char('\t'));
        if (cols.size() < 5 || cols.at(0).isEmpty() || cols.at(3).isEmpty()) {
            continue;
        }
        const QString &id = cols.at(0);
        const QString text = cols.at(3);
        if (!emojiEnabled && entryHasEmoji(text)) {
            continue;
        }
        auto it = categoryIndex.constFind(id);
        int index = -1;
        if (it == categoryIndex.constEnd()) {
            index = categories.size();
            categoryIndex.insert(id, index);
            categories.append(Category{id, cols.at(1), {}});
        } else {
            index = it.value();
        }
        categories[index].entries.append(text);
    }

    QSet<QString> used;
    QVariantList groups;

    auto entriesOf = [&](const QString &catId) -> QStringList {
        used.insert(catId);
        const auto it = categoryIndex.constFind(catId);
        if (it == categoryIndex.constEnd()) {
            return {};
        }
        return categories.at(*it).entries;
    };

    auto makeSection = [](const QString &id, const QString &title,
                          const QStringList &entries) -> QVariantMap {
        QVariantMap section;
        section.insert(QStringLiteral("id"), id);
        section.insert(QStringLiteral("title"), title);
        section.insert(QStringLiteral("entries"), toVariantList(entries));
        return section;
    };

    auto addGroup = [&](const QString &id, const QString &title,
                        const QString &kind, bool includeAll,
                        const QVariantList &sections) {
        if (sections.isEmpty()) {
            return;
        }
        QVariantMap group;
        group.insert(QStringLiteral("id"), id);
        group.insert(QStringLiteral("title"), title);
        group.insert(QStringLiteral("kind"), kind);
        group.insert(QStringLiteral("hasAll"), includeAll && sections.size() > 1);
        group.insert(QStringLiteral("sections"), sections);
        groups.append(group);
    };

    auto addCategorySection = [&](QVariantList &sections,
                                  const QString &catId,
                                  const QString &title) {
        const QStringList entries = entriesOf(catId);
        if (!entries.isEmpty()) {
            sections.append(makeSection(catId, title, entries));
        }
    };

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("commonSymbols"),
                           QStringLiteral("常用符号"));
        addCategorySection(sections, QStringLiteral("emailSuffixes"),
                           QStringLiteral("邮箱后缀"));
        addGroup(QStringLiteral("common"), QStringLiteral("常用符号"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("punctuationSymbols"),
                           QStringLiteral("中文标点"));
        addCategorySection(sections, QStringLiteral("englishSymbols"),
                           QStringLiteral("英文标点"));
        addGroup(QStringLiteral("punctuation"), QStringLiteral("标点符号"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("numericSymbols"),
                           QStringLiteral("数字序号"));
        addCategorySection(sections, QStringLiteral("superscriptSubscript"),
                           QStringLiteral("上下标"));
        addGroup(QStringLiteral("numbers"), QStringLiteral("数字序号"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("mathematicalSymbols"),
                           QStringLiteral("数学符号"));
        addCategorySection(sections, QStringLiteral("unitSymbols"),
                           QStringLiteral("单位符号"));
        addCategorySection(sections, QStringLiteral("currencySymbols"),
                           QStringLiteral("货币符号"));
        addGroup(QStringLiteral("math"), QStringLiteral("数学/单位"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("greekAlphabet"),
                           QStringLiteral("希腊字母"));
        QStringList latin;
        for (char c = 'A'; c <= 'Z'; ++c) {
            latin.append(QString(QChar(c)));
        }
        for (char c = 'a'; c <= 'z'; ++c) {
            latin.append(QString(QChar(c)));
        }
        sections.append(makeSection(QStringLiteral("latin"), QStringLiteral("拉丁字母"),
                                    latin));
        addCategorySection(sections, QStringLiteral("englishLetters"),
                           QStringLiteral("花体字母"));
        addGroup(QStringLiteral("greekLatin"), QStringLiteral("希腊/拉丁"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("pinyinSymbols"),
                           QStringLiteral("注音符号"));
        addGroup(QStringLiteral("pinyin"), QStringLiteral("拼音/注音"),
                 QStringLiteral("symbol"), false, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("circledChinese"),
                           QStringLiteral("带圈字母"));
        addGroup(QStringLiteral("chinese"), QStringLiteral("带圈字符"),
                 QStringLiteral("symbol"), false, sections);
    }

    {
        QStringList hiragana;
        QStringList katakana;
        QStringList other;
        const QStringList entries = entriesOf(QStringLiteral("japaneseSymbols"));
        for (const QString &entry : entries) {
            const ushort cp = entry.at(0).unicode();
            if (cp >= 0x3040 && cp <= 0x309F) {
                hiragana.append(entry);
            } else if ((cp >= 0x30A0 && cp <= 0x30FF) ||
                       (cp >= 0x31F0 && cp <= 0x31FF)) {
                katakana.append(entry);
            } else {
                other.append(entry);
            }
        }
        QVariantList sections;
        if (!hiragana.isEmpty()) {
            sections.append(makeSection(QStringLiteral("hiragana"),
                                        QStringLiteral("平假名"), hiragana));
        }
        if (!katakana.isEmpty()) {
            sections.append(makeSection(QStringLiteral("katakana"),
                                        QStringLiteral("片假名"), katakana));
        }
        if (!other.isEmpty()) {
            sections.append(makeSection(QStringLiteral("japaneseOther"),
                                        QStringLiteral("其他"), other));
        }
        addGroup(QStringLiteral("japanese"), QStringLiteral("日文字符"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("koreanSymbols"),
                           QStringLiteral("韩文符号"));
        addGroup(QStringLiteral("korean"), QStringLiteral("韩文字符"),
                 QStringLiteral("symbol"), false, sections);
    }

    {
        QVariantList sections;
        addCategorySection(sections, QStringLiteral("graphicalSymbols"),
                           QStringLiteral("图形符号"));
        addCategorySection(sections, QStringLiteral("arrowSymbols"),
                           QStringLiteral("箭头符号"));
        addCategorySection(sections, QStringLiteral("musicSymbols"),
                           QStringLiteral("音乐符号"));
        addCategorySection(sections, QStringLiteral("zodiacSymbols"),
                           QStringLiteral("星座符号"));
        addGroup(QStringLiteral("graphics"), QStringLiteral("图形/箭头"),
                 QStringLiteral("symbol"), true, sections);
    }

    {
        QVariantList sections;
        for (const Category &cat : categories) {
            if (!cat.id.startsWith(QStringLiteral("emoji_"))) {
                continue;
            }
            used.insert(cat.id);
            if (!emojiEnabled || cat.entries.isEmpty()) {
                continue;
            }
            QString title = cat.title;
            const int dot = title.indexOf(QChar(0x00B7));
            if (dot >= 0) {
                title = title.mid(dot + 1);
            }
            sections.append(makeSection(cat.id, title, cat.entries));
        }
        addGroup(QStringLiteral("emoji"), QStringLiteral("Emoji 表情"),
                 QStringLiteral("emoji"), false, sections);
    }

    {
        QVariantList sections;
        for (const Category &cat : categories) {
            if (!cat.id.startsWith(QStringLiteral("kaomoji"))) {
                continue;
            }
            used.insert(cat.id);
            if (cat.entries.isEmpty()) {
                continue;
            }
            QString title = cat.title;
            if (title.startsWith(QStringLiteral("颜文字"))) {
                title = title.mid(3);
                if (title.startsWith(QChar(0x00B7))) {
                    title = title.mid(1);
                }
            }
            sections.append(makeSection(cat.id, title, cat.entries));
        }
        addGroup(QStringLiteral("kaomoji"), QStringLiteral("颜文字"),
                 QStringLiteral("kaomoji"), false, sections);
    }

    {
        QVariantList sections;
        for (const Category &cat : categories) {
            if (used.contains(cat.id) || cat.entries.isEmpty()) {
                continue;
            }
            sections.append(makeSection(cat.id, cat.title, cat.entries));
        }
        addGroup(QStringLiteral("other"), QStringLiteral("其他符号"),
                 QStringLiteral("symbol"), true, sections);
    }

    return groups;
}

SymbolPanelData loadSymbolPanelData() {
    SymbolPanelData data;
    data.emojiEnabled = parseConfigEmojiEnabled();
    QFile file(QStringLiteral(":/cyime/data/symbols.tsv"));
    if (!file.open(QIODevice::ReadOnly)) {
        qWarning() << "cyime-ui: embedded symbols.tsv is unavailable";
        data.loaded = false;
        return data;
    }
    data.groups = buildSymbolGroups(QString::fromUtf8(file.readAll()),
                                    data.emojiEnabled);
    data.loaded = true;
    return data;
}

} // namespace cyime_ui
