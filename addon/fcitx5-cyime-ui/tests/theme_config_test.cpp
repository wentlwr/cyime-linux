#include "theme_config.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QTemporaryDir>

#include <cstdio>

namespace {

int failures = 0;

void check(bool ok, const char *message) {
    if (!ok) {
        std::fprintf(stderr, "theme_config_test: FAIL: %s\n", message);
        ++failures;
    }
}

void writeFile(const QString &path, const QByteArray &data) {
    QDir().mkpath(QFileInfo(path).absolutePath());
    QFile file(path);
    if (file.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
        file.write(data);
    }
}

} // namespace

int main() {
    using namespace cyime_ui;

    check(parseAppearanceTheme(QStringLiteral(
              "version = 4\n[appearance]\ntheme = \"midnight\"\n"
              "font_size = 18.0\n[schema]\ntheme = \"ignored\"\n")) ==
              QStringLiteral("midnight"),
          "reads theme from [appearance]");
    check(parseAppearanceTheme(QStringLiteral(
              "[appearance]\r\n# theme = \"commented\"\r\n"
              "theme = 'paper' # inline comment\r\n")) ==
              QStringLiteral("paper"),
          "handles CRLF, single quotes and comments");
    check(parseAppearanceTheme(QStringLiteral(
              "[appearance]\ntheme = \"mid\\u006eight\"\n")) ==
              QStringLiteral("midnight"),
          "handles TOML string escapes");
    check(parseAppearanceTheme(QStringLiteral(
              "theme = \"paper\"\n[appearance]\nother = 1\n")) ==
              QStringLiteral("paper"),
          "falls back to legacy top-level theme");
    check(parseAppearanceTheme(QStringLiteral(
              "[appearance]\ndark_mode = true\n")).isEmpty(),
          "missing theme yields empty result");

    check(sanitizeThemeId(QStringLiteral("midnight")) ==
              QStringLiteral("midnight"),
          "keeps valid theme id");
    check(sanitizeThemeId(QStringLiteral("../etc")) ==
              QStringLiteral("aurora"),
          "rejects slash traversal");
    check(sanitizeThemeId(QStringLiteral("..")) == QStringLiteral("aurora"),
          "rejects dot-dot");
    check(sanitizeThemeId(QString()) == QStringLiteral("aurora"),
          "empty id falls back to aurora");

    QTemporaryDir dir;
    check(dir.isValid(), "temporary dir created");
    if (dir.isValid()) {
        const QString root = dir.path();
        qputenv("CYIME_HOME", root.toUtf8());
        qunsetenv("CYIME_UI_THEME");
        qunsetenv("CYIME_THEME");
        qunsetenv("XDG_CONFIG_HOME");
        check(configFilePath() == root + QStringLiteral("/config/cyime/config.toml"),
              "CYIME_HOME selects <home>/config/cyime/config.toml");

        const QString configPath = configFilePath();
        writeFile(configPath,
                  "[appearance]\ntheme = \"midnight\"\n");
        check(effectiveThemeId() == QStringLiteral("midnight"),
              "effective theme comes from config.toml");

        writeFile(configPath, "[appearance]\ntheme = \"..\"\n");
        check(effectiveThemeId() == QStringLiteral("aurora"),
              "invalid configured id falls back to aurora");

        qputenv("CYIME_UI_THEME", "paper");
        check(effectiveThemeId() == QStringLiteral("paper"),
              "CYIME_UI_THEME overrides config");
        qunsetenv("CYIME_UI_THEME");
        qputenv("CYIME_THEME", "nocturne");
        check(effectiveThemeId() == QStringLiteral("nocturne"),
              "CYIME_THEME overrides config");
        qunsetenv("CYIME_THEME");

        const QStringList dirs = themeSearchDirectories();
        check(dirs.contains(root + QStringLiteral("/data/cyime/themes")),
              "CYIME_HOME data theme dir searched");
        check(dirs.contains(root + QStringLiteral("/usr-share-cyime/themes")),
              "CYIME_HOME system theme dir searched");
    }

    if (failures == 0) {
        std::printf("theme_config_test: PASS\n");
        return 0;
    }
    std::fprintf(stderr, "theme_config_test: %d failure(s)\n", failures);
    return 1;
}
