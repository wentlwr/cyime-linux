#include "theme_config.h"

#include <QByteArray>
#include <QDir>
#include <QFile>

namespace cyime_ui {
namespace {

QString parseTomlStringValue(const QString &raw) {
    const QString value = raw.trimmed();
    if (value.isEmpty()) {
        return {};
    }
    const QChar quote = value.at(0);
    if (quote == QLatin1Char('\'')) {
        const int end = value.indexOf(QLatin1Char('\''), 1);
        return end < 0 ? QString() : value.mid(1, end - 1);
    }
    if (quote != QLatin1Char('"')) {
        return {};
    }
    QString out;
    for (int i = 1; i < value.size(); ++i) {
        const QChar c = value.at(i);
        if (c == QLatin1Char('"')) {
            return out;
        }
        if (c != QLatin1Char('\\')) {
            out.append(c);
            continue;
        }
        ++i;
        if (i >= value.size()) {
            return {};
        }
        const QChar escape = value.at(i);
        switch (escape.unicode()) {
        case 'b':
            out.append(QLatin1Char('\b'));
            break;
        case 't':
            out.append(QLatin1Char('\t'));
            break;
        case 'n':
            out.append(QLatin1Char('\n'));
            break;
        case 'f':
            out.append(QLatin1Char('\f'));
            break;
        case 'r':
            out.append(QLatin1Char('\r'));
            break;
        case '"':
            out.append(QLatin1Char('"'));
            break;
        case '\\':
            out.append(QLatin1Char('\\'));
            break;
        case 'u':
        case 'U': {
            const int digits = escape == QLatin1Char('u') ? 4 : 8;
            if (i + digits >= value.size()) {
                return {};
            }
            bool ok = false;
            const uint code = value.mid(i + 1, digits).toUInt(&ok, 16);
            if (!ok || code > 0x10FFFF) {
                return {};
            }
            i += digits;
            const char32_t cp = static_cast<char32_t>(code);
            out.append(QString::fromUcs4(&cp, 1));
            break;
        }
        default:
            out.append(escape);
            break;
        }
    }
    return {};
}

QString tomlKey(const QString &raw) {
    const QString key = raw.trimmed();
    if (key.size() >= 2 &&
        (key.startsWith(QLatin1Char('"')) || key.startsWith(QLatin1Char('\'')))) {
        const QString unquoted = parseTomlStringValue(key);
        if (!unquoted.isEmpty()) {
            return unquoted;
        }
    }
    return key;
}

} // namespace

QString expandEnvPath(const char *name) {
    const QString raw = qEnvironmentVariable(name).trimmed();
    if (raw.isEmpty()) {
        return {};
    }
    if (raw == QLatin1String("~")) {
        return QDir::homePath();
    }
    if (raw.startsWith(QLatin1String("~/"))) {
        return QDir::cleanPath(QDir::homePath() + raw.mid(1));
    }
    return QDir::cleanPath(raw);
}

QString configFilePath() {
    const QString cyimeHome = expandEnvPath("CYIME_HOME");
    QString configHome;
    if (!cyimeHome.isEmpty()) {
        configHome = cyimeHome + QStringLiteral("/config");
    } else {
        configHome = expandEnvPath("XDG_CONFIG_HOME");
        if (configHome.isEmpty()) {
            configHome = QDir::homePath() + QStringLiteral("/.config");
        }
    }
    return configHome + QStringLiteral("/cyime/config.toml");
}

QString parseAppearanceTheme(const QString &toml) {
    QString section;
    QString legacyTheme;
    const QStringList lines = toml.split(QLatin1Char('\n'));
    for (QString line : lines) {
        if (line.endsWith(QLatin1Char('\r'))) {
            line.chop(1);
        }
        const QString trimmed = line.trimmed();
        if (trimmed.isEmpty() || trimmed.startsWith(QLatin1Char('#'))) {
            continue;
        }
        if (trimmed.startsWith(QLatin1Char('['))) {
            const int close = trimmed.indexOf(QLatin1Char(']'));
            section = close > 0 ? trimmed.mid(1, close - 1).trimmed()
                                : QString();
            continue;
        }
        const int eq = trimmed.indexOf(QLatin1Char('='));
        if (eq <= 0) {
            continue;
        }
        if (tomlKey(trimmed.left(eq)) != QLatin1String("theme")) {
            continue;
        }
        const QString value = parseTomlStringValue(trimmed.mid(eq + 1));
        if (value.isEmpty()) {
            continue;
        }
        if (section == QLatin1String("appearance")) {
            return value;
        }
        if (section.isEmpty() && legacyTheme.isEmpty()) {
            legacyTheme = value;
        }
    }
    return legacyTheme;
}

QString configuredThemeFromFile() {
    QFile file(configFilePath());
    if (!file.open(QIODevice::ReadOnly)) {
        return {};
    }
    return parseAppearanceTheme(QString::fromUtf8(file.readAll()));
}

QString envThemeOverride() {
    QString id = qEnvironmentVariable("CYIME_UI_THEME");
    if (id.isEmpty()) {
        id = qEnvironmentVariable("CYIME_THEME");
    }
    return id;
}

QString sanitizeThemeId(const QString &themeId) {
    if (themeId.isEmpty() || themeId.contains(QLatin1Char('/')) ||
        themeId.contains(QLatin1Char('\\')) ||
        themeId == QLatin1String(".") || themeId == QLatin1String("..")) {
        return QStringLiteral("aurora");
    }
    return themeId;
}

QString effectiveThemeId() {
    const QString env = envThemeOverride();
    if (!env.isEmpty()) {
        return sanitizeThemeId(env);
    }
    const QString configured = configuredThemeFromFile();
    if (!configured.isEmpty()) {
        return sanitizeThemeId(configured);
    }
    return QStringLiteral("aurora");
}

QStringList themeSearchDirectories() {
    QStringList dirs;
    const QString envDir = qEnvironmentVariable("CYIME_THEME_DIR").trimmed();
    if (!envDir.isEmpty()) {
        dirs << QDir::cleanPath(envDir);
    }
    const QString cyimeHome = expandEnvPath("CYIME_HOME");
    const QString envData = expandEnvPath("CYIME_DATA_DIR");
    if (!envData.isEmpty()) {
        dirs << QDir::cleanPath(envData + QStringLiteral("/themes"));
    }
    QString dataHome = expandEnvPath("XDG_DATA_HOME");
    if (dataHome.isEmpty()) {
        dataHome = QDir::homePath() + QStringLiteral("/.local/share");
    }
    dirs << QDir::cleanPath(dataHome + QStringLiteral("/cyime/themes"));
    if (!cyimeHome.isEmpty()) {
        dirs << QDir::cleanPath(cyimeHome +
                                QStringLiteral("/data/cyime/themes"));
        dirs << QDir::cleanPath(cyimeHome +
                                QStringLiteral("/usr-share-cyime/themes"));
    } else {
        QString systemData = expandEnvPath("CYIME_SYSTEM_DATA_DIR");
        if (systemData.isEmpty()) {
            systemData = QStringLiteral("/usr/share/cyime");
        }
        dirs << QDir::cleanPath(systemData + QStringLiteral("/themes"));
    }
    QByteArray dataDirs = qgetenv("XDG_DATA_DIRS");
    if (dataDirs.isEmpty()) {
        dataDirs = "/usr/local/share:/usr/share";
    }
    for (const QString &dir : QString::fromLocal8Bit(dataDirs).split(
             QLatin1Char(':'), Qt::SkipEmptyParts)) {
        dirs << QDir::cleanPath(dir + QStringLiteral("/cyime/themes"));
    }
#ifdef CYIME_UI_SOURCE_THEME_DIR
    dirs << QStringLiteral(CYIME_UI_SOURCE_THEME_DIR);
#endif
    dirs.removeDuplicates();
    return dirs;
}

} // namespace cyime_ui
