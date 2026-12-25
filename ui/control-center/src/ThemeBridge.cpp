#include "ThemeBridge.h"

#include "Paths.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonParseError>
#include <QSet>
#include <QStandardPaths>

namespace {

double numberOr(const QJsonValue &v, double fallback)
{
    return v.isDouble() ? v.toDouble() : fallback;
}

QVariantMap buildPreview(const QVariantMap &colors, const QVariantMap &fonts, const QVariantMap &metrics)
{
    Q_UNUSED(colors)
    Q_UNUSED(fonts)
    Q_UNUSED(metrics)
    QVariantList items;
    const QStringList texts = {QStringLiteral("你好"), QStringLiteral("拟好"), QStringLiteral("妮好"), QStringLiteral("你号")};
    const QStringList comments = {QStringLiteral("nǐ hǎo"), QStringLiteral("nǐ hǎo"), QStringLiteral("nī hǎo"), QStringLiteral("nǐ hào")};
    for (int i = 0; i < texts.size(); ++i) {
        QVariantMap item;
        item.insert(QStringLiteral("label"), QString::number(i + 1));
        item.insert(QStringLiteral("text"), texts.at(i));
        item.insert(QStringLiteral("comment"), comments.at(i));
        items.append(item);
    }
    QVariantMap out;
    out.insert(QStringLiteral("preedit"), QStringLiteral("nihao"));
    out.insert(QStringLiteral("candidates"), items);
    return out;
}

QString expandToAbsolute(const QString &raw)
{
    if (raw.isEmpty()) {
        return QString();
    }
    QString path = raw;
    if (path == QLatin1String("~")) {
        path = QDir::homePath();
    } else if (path.startsWith(QLatin1String("~/"))) {
        path = QDir::homePath() + path.mid(1);
    }
    return QDir::cleanPath(path);
}

} // namespace

ThemeBridge::ThemeBridge(QObject *parent)
    : QObject(parent)
{
    QStringList dirs;
    const QString envData = qEnvironmentVariable("CYIME_DATA_DIR");
    if (!envData.isEmpty()) {
        dirs << QDir(expandToAbsolute(envData)).filePath(QStringLiteral("themes"));
    } else {
        dirs << QDir(cyimeResolvePaths().dataDir).filePath(QStringLiteral("themes"));
    }
    const QString xdgData = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
    if (!xdgData.isEmpty()) {
        dirs << QDir(xdgData).filePath(QStringLiteral("cyime/themes"));
    }
    const CyimePaths paths = cyimeResolvePaths();
    dirs << QDir(QCoreApplication::applicationDirPath()).filePath(QStringLiteral("../share/cyime/themes"));
    dirs << paths.systemThemesDir;
#ifdef CYIME_SOURCE_DATA_DIR
    const QString sourceData = QStringLiteral(CYIME_SOURCE_DATA_DIR);
    if (!sourceData.isEmpty()) {
        dirs << QDir(sourceData).filePath(QStringLiteral("themes"));
    }
#endif
    QSet<QString> seen;
    for (const QString &d : dirs) {
        const QString cleaned = QDir::cleanPath(d);
        if (cleaned.isEmpty() || seen.contains(cleaned)) {
            continue;
        }
        seen.insert(cleaned);
        m_searchDirs << cleaned;
    }
    reload();
}

QVariantMap ThemeBridge::themeToMap(const QString &id, const QJsonObject &raw, const QString &path) const
{
    QJsonObject cleaned = raw;
    cleaned.remove(QStringLiteral("$schema"));

    QVariantMap out;
    out.insert(QStringLiteral("id"), id);
    out.insert(QStringLiteral("name"), raw.value(QStringLiteral("name")).toString(id));
    out.insert(QStringLiteral("path"), path);

    const QJsonObject colorsIn = raw.value(QStringLiteral("colors")).toObject();
    QVariantMap colors;
    for (auto it = colorsIn.begin(); it != colorsIn.end(); ++it) {
        if (it.value().isString()) {
            colors.insert(it.key(), it.value().toString());
        }
    }
    auto firstColor = [&colors](std::initializer_list<const char *> keys) -> QString {
        for (const char *k : keys) {
            const QString key = QString::fromLatin1(k);
            const QVariant v = colors.value(key);
            if (v.isValid() && !v.toString().isEmpty()) {
                return v.toString();
            }
        }
        return QString();
    };
    auto fill = [&colors, &firstColor](const char *target, std::initializer_list<const char *> sources) {
        const QString t = QString::fromLatin1(target);
        if (colors.contains(t) && !colors.value(t).toString().isEmpty()) {
            return;
        }
        const QString v = firstColor(sources);
        if (!v.isEmpty()) {
            colors.insert(t, v);
        }
    };
    fill("background", {"background", "bg"});
    fill("text", {"text", "fg"});
    fill("panel", {"panel", "candidate_bg", "bg"});
    fill("card", {"card", "candidate_bg", "panel", "bg"});
    fill("subtext", {"subtext", "comment_fg", "fg"});
    fill("muted", {"muted", "comment_fg", "subtext"});
    fill("accent", {"accent", "primary"});
    fill("accent_text", {"accent_text", "accent_fg"});
    fill("selected_bg", {"selected_bg", "highlight_bg", "candidate_bg"});
    fill("selected_text", {"selected_text", "highlight_fg", "fg"});
    fill("preedit_bg", {"preedit_bg", "candidate_bg", "bg"});
    fill("preedit_text", {"preedit_text", "preedit_fg", "fg"});
    fill("error", {"error"});
    fill("border", {"border"});
    fill("warning", {"warning"});
    fill("success", {"success"});
    out.insert(QStringLiteral("colors"), colors);

    const QJsonObject metricsIn = raw.value(QStringLiteral("metrics")).toObject();
    double panelRadius = 12.0;
    double candidateRadius = 8.0;
    const QJsonValue radiusValue = raw.value(QStringLiteral("radius"));
    if (radiusValue.isObject()) {
        const QJsonObject ro = radiusValue.toObject();
        panelRadius = numberOr(ro.value(QStringLiteral("panel")), panelRadius);
        candidateRadius = numberOr(ro.value(QStringLiteral("candidate")), panelRadius);
    } else if (radiusValue.isDouble()) {
        panelRadius = radiusValue.toDouble();
        candidateRadius = panelRadius;
    }
    QVariantMap radiusMap;
    radiusMap.insert(QStringLiteral("panel"), panelRadius);
    radiusMap.insert(QStringLiteral("candidate"), candidateRadius);
    out.insert(QStringLiteral("radiusMap"), radiusMap);

    QVariantMap metrics;
    metrics.insert(QStringLiteral("windowRadius"), static_cast<int>(panelRadius));
    metrics.insert(QStringLiteral("panelRadius"), static_cast<int>(panelRadius));
    metrics.insert(QStringLiteral("candidateRadius"), static_cast<int>(candidateRadius));
    metrics.insert(QStringLiteral("preeditRadius"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("preedit_radius")), candidateRadius)));
    metrics.insert(QStringLiteral("panelPadding"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("panel_padding")),
                                                                           numberOr(metricsIn.value(QStringLiteral("padding_x")), 10))));
    metrics.insert(QStringLiteral("paddingX"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("padding_x")),
                                                                        numberOr(metricsIn.value(QStringLiteral("panel_padding")), 12))));
    metrics.insert(QStringLiteral("paddingY"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("padding_y")),
                                                                        numberOr(metricsIn.value(QStringLiteral("panel_padding")), 8))));
    metrics.insert(QStringLiteral("candidateGap"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("candidate_gap")), 6)));
    metrics.insert(QStringLiteral("fontSize"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("font_size")), 15)));
    metrics.insert(QStringLiteral("candidateFontSize"), static_cast<int>(numberOr(metricsIn.value(QStringLiteral("candidate_font_size")), 15)));
    out.insert(QStringLiteral("metrics"), metrics);

    const QJsonObject fontsIn = raw.value(QStringLiteral("fonts")).toObject();
    QVariantMap fonts;
    for (auto it = fontsIn.begin(); it != fontsIn.end(); ++it) {
        if (it.value().isString()) {
            fonts.insert(it.key(), it.value().toString());
        } else if (it.value().isArray()) {
            fonts.insert(it.key(), it.value().toArray().toVariantList());
        }
    }
    out.insert(QStringLiteral("fonts"), fonts);

    out.insert(QStringLiteral("opacity"), numberOr(raw.value(QStringLiteral("opacity")), 0.97));
    out.insert(QStringLiteral("radius"), panelRadius);
    out.insert(QStringLiteral("dark"), raw.value(QStringLiteral("dark")).toBool());
    out.insert(QStringLiteral("preview"), buildPreview(colors, fonts, metrics));
    out.insert(QStringLiteral("raw"), cleaned.toVariantMap());
    return out;
}

void ThemeBridge::reload()
{
    m_themes.clear();
    m_warnings.clear();
    QSet<QString> seenIds;
    for (const QString &dirPath : m_searchDirs) {
        QDir dir(dirPath);
        if (!dir.exists()) {
            continue;
        }
        const QFileInfoList files = dir.entryInfoList({QStringLiteral("*.json")}, QDir::Files, QDir::Name);
        for (const QFileInfo &fi : files) {
            if (fi.fileName().compare(QLatin1String("index.json"), Qt::CaseInsensitive) == 0) {
                continue;
            }
            QFile file(fi.absoluteFilePath());
            if (!file.open(QIODevice::ReadOnly)) {
                m_warnings << QStringLiteral("无法读取主题文件 %1：%2").arg(fi.absoluteFilePath(), file.errorString());
                continue;
            }
            QJsonParseError err;
            const QJsonDocument doc = QJsonDocument::fromJson(file.readAll(), &err);
            if (err.error != QJsonParseError::NoError || !doc.isObject()) {
                m_warnings << QStringLiteral("主题文件 %1 不是有效的 JSON：%2").arg(fi.absoluteFilePath(), err.errorString());
                continue;
            }
            const QJsonObject raw = doc.object();
            if (!raw.value(QStringLiteral("colors")).isObject()) {
                continue;
            }
            const QString id = raw.value(QStringLiteral("id")).toString(fi.completeBaseName());
            if (id.isEmpty() || seenIds.contains(id)) {
                continue;
            }
            seenIds.insert(id);
            m_themes.append(themeToMap(id, raw, fi.absoluteFilePath()));
        }
    }

    QString wanted = m_activeId;
    if (wanted.isEmpty()) {
        wanted = QStringLiteral("aurora");
    }
    QVariantMap chosen;
    QString chosenId;
    for (const QVariant &v : m_themes) {
        const QVariantMap t = v.toMap();
        if (t.value(QStringLiteral("id")).toString() == wanted) {
            chosen = t;
            chosenId = wanted;
            break;
        }
    }
    if (chosen.isEmpty() && !m_themes.isEmpty()) {
        chosen = m_themes.first().toMap();
        chosenId = chosen.value(QStringLiteral("id")).toString();
    }
    m_active = chosen;
    m_activeId = chosenId;
    emit themesChanged();
    emit activeThemeChanged();
}

QVariantMap ThemeBridge::colors() const
{
    return m_active.value(QStringLiteral("colors")).toMap();
}

QVariantMap ThemeBridge::metrics() const
{
    return m_active.value(QStringLiteral("metrics")).toMap();
}

QVariantMap ThemeBridge::fonts() const
{
    return m_active.value(QStringLiteral("fonts")).toMap();
}

bool ThemeBridge::dark() const
{
    return m_darkMode;
}

QVariantMap ThemeBridge::uiColors() const
{
    QVariantMap c;
    if (m_darkMode) {
        c.insert(QStringLiteral("background"), QStringLiteral("#1b1f2a"));
        c.insert(QStringLiteral("panel"), QStringLiteral("#232838"));
        c.insert(QStringLiteral("card"), QStringLiteral("#2a3042"));
        c.insert(QStringLiteral("text"), QStringLiteral("#f2f4f8"));
        c.insert(QStringLiteral("subtext"), QStringLiteral("#a8b0c3"));
        c.insert(QStringLiteral("muted"), QStringLiteral("#a8b0c3"));
        c.insert(QStringLiteral("border"), QStringLiteral("#3a4257"));
        c.insert(QStringLiteral("accent"), QStringLiteral("#6c8cff"));
        c.insert(QStringLiteral("accent_text"), QStringLiteral("#ffffff"));
        c.insert(QStringLiteral("selected_bg"), QStringLiteral("#33405f"));
        c.insert(QStringLiteral("selected_text"), QStringLiteral("#f2f4f8"));
        c.insert(QStringLiteral("preedit_bg"), QStringLiteral("#262d3f"));
        c.insert(QStringLiteral("preedit_text"), QStringLiteral("#f2f4f8"));
        c.insert(QStringLiteral("error"), QStringLiteral("#e5534b"));
        c.insert(QStringLiteral("warning"), QStringLiteral("#d99a2b"));
        c.insert(QStringLiteral("success"), QStringLiteral("#3fb27f"));
    } else {
        c.insert(QStringLiteral("background"), QStringLiteral("#f4f5f8"));
        c.insert(QStringLiteral("panel"), QStringLiteral("#ffffff"));
        c.insert(QStringLiteral("card"), QStringLiteral("#ffffff"));
        c.insert(QStringLiteral("text"), QStringLiteral("#1c2030"));
        c.insert(QStringLiteral("subtext"), QStringLiteral("#5d6475"));
        c.insert(QStringLiteral("muted"), QStringLiteral("#5d6475"));
        c.insert(QStringLiteral("border"), QStringLiteral("#d5dae5"));
        c.insert(QStringLiteral("accent"), QStringLiteral("#2f6fed"));
        c.insert(QStringLiteral("accent_text"), QStringLiteral("#ffffff"));
        c.insert(QStringLiteral("selected_bg"), QStringLiteral("#dbe6ff"));
        c.insert(QStringLiteral("selected_text"), QStringLiteral("#1c2030"));
        c.insert(QStringLiteral("preedit_bg"), QStringLiteral("#eef2fb"));
        c.insert(QStringLiteral("preedit_text"), QStringLiteral("#1c2030"));
        c.insert(QStringLiteral("error"), QStringLiteral("#e5534b"));
        c.insert(QStringLiteral("warning"), QStringLiteral("#b7791f"));
        c.insert(QStringLiteral("success"), QStringLiteral("#2e8b61"));
    }
    return c;
}

int ThemeBridge::radius() const
{
    if (m_active.contains(QStringLiteral("radius"))) {
        return static_cast<int>(m_active.value(QStringLiteral("radius")).toDouble());
    }
    return 10;
}

QString ThemeBridge::token(const QString &key, const QString &fallback) const
{
    const QVariantMap c = uiColors();
    const QVariant v = c.value(key);
    if (v.isValid() && !v.toString().isEmpty()) {
        return v.toString();
    }
    return fallback;
}

QVariantMap ThemeBridge::theme(const QString &id) const
{
    for (const QVariant &v : m_themes) {
        const QVariantMap t = v.toMap();
        if (t.value(QStringLiteral("id")).toString() == id) {
            return t;
        }
    }
    return QVariantMap();
}

void ThemeBridge::setActiveTheme(const QString &id)
{
    if (id.isEmpty() || id == m_activeId) {
        return;
    }
    const QVariantMap t = theme(id);
    if (t.isEmpty()) {
        return;
    }
    m_active = t;
    m_activeId = id;
    emit activeThemeChanged();
}

void ThemeBridge::setDarkMode(bool dark)
{
    if (m_darkMode == dark) {
        return;
    }
    m_darkMode = dark;
    emit uiModeChanged();
}
