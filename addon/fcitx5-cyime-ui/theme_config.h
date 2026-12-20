#ifndef CYIME_UI_THEME_CONFIG_H_
#define CYIME_UI_THEME_CONFIG_H_

#include <QString>
#include <QStringList>

namespace cyime_ui {

// Mirrors cyimeEnvPath() in ui/control-center/src/Paths.h.
QString expandEnvPath(const char *name);

// Resolves $CYIME_HOME/config/cyime/config.toml or
// $XDG_CONFIG_HOME/cyime/config.toml like crates/cyime-protocol/src/paths.rs.
QString configFilePath();

// Extract appearance.theme (or legacy root theme) from TOML text.
QString parseAppearanceTheme(const QString &toml);

// Read appearance.theme from the saved config file; empty when unavailable.
QString configuredThemeFromFile();

// CYIME_UI_THEME, then CYIME_THEME; empty when neither is set.
QString envThemeOverride();

// Rejects path separators and dot segments, empty/unsafe ids become aurora.
QString sanitizeThemeId(const QString &themeId);

// Environment override > saved config appearance.theme > aurora.
QString effectiveThemeId();

// Ordered theme directories shared with the control center conventions.
QStringList themeSearchDirectories();

} // namespace cyime_ui

#endif // CYIME_UI_THEME_CONFIG_H_
