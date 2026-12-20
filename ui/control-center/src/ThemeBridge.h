#pragma once

#include <QJsonObject>
#include <QObject>
#include <QStringList>
#include <QVariantList>
#include <QVariantMap>

// Loads theme JSON documents (name, colors, metrics, fonts, radius, dark) from
// the CyIME data directories and exposes them to QML for live previews.
class ThemeBridge : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QVariantList themes READ themes NOTIFY themesChanged)
    Q_PROPERTY(QVariantMap activeTheme READ activeTheme NOTIFY activeThemeChanged)
    Q_PROPERTY(QString activeId READ activeId NOTIFY activeThemeChanged)
    Q_PROPERTY(QStringList searchDirs READ searchDirs CONSTANT)
    Q_PROPERTY(QStringList warnings READ warnings NOTIFY themesChanged)
    Q_PROPERTY(QVariantMap colors READ colors NOTIFY activeThemeChanged)
    Q_PROPERTY(QVariantMap metrics READ metrics NOTIFY activeThemeChanged)
    Q_PROPERTY(QVariantMap fonts READ fonts NOTIFY activeThemeChanged)
    Q_PROPERTY(bool dark READ dark NOTIFY uiModeChanged)
    Q_PROPERTY(int radius READ radius NOTIFY activeThemeChanged)
    Q_PROPERTY(QString bg READ bg NOTIFY uiModeChanged)
    Q_PROPERTY(QString panel READ panel NOTIFY uiModeChanged)
    Q_PROPERTY(QString card READ card NOTIFY uiModeChanged)
    Q_PROPERTY(QString textColor READ textColor NOTIFY uiModeChanged)
    Q_PROPERTY(QString subtext READ subtext NOTIFY uiModeChanged)
    Q_PROPERTY(QString border READ border NOTIFY uiModeChanged)
    Q_PROPERTY(QString accent READ accent NOTIFY uiModeChanged)
    Q_PROPERTY(QString accentText READ accentText NOTIFY uiModeChanged)
    Q_PROPERTY(QString selectedBg READ selectedBg NOTIFY uiModeChanged)
    Q_PROPERTY(QString selectedText READ selectedText NOTIFY uiModeChanged)
    Q_PROPERTY(QString preeditBg READ preeditBg NOTIFY uiModeChanged)
    Q_PROPERTY(QString preeditText READ preeditText NOTIFY uiModeChanged)
    Q_PROPERTY(QString danger READ danger NOTIFY uiModeChanged)
    Q_PROPERTY(QString warning READ warning NOTIFY uiModeChanged)
    Q_PROPERTY(QString success READ success NOTIFY uiModeChanged)
    Q_PROPERTY(QString muted READ muted NOTIFY uiModeChanged)

public:
    explicit ThemeBridge(QObject *parent = nullptr);

    QVariantMap colors() const;
    QVariantMap metrics() const;
    QVariantMap fonts() const;
    bool dark() const;
    int radius() const;
    QString bg() const { return token(QStringLiteral("background"), dark() ? QStringLiteral("#1b1f2a") : QStringLiteral("#f4f5f8")); }
    QString panel() const { return token(QStringLiteral("panel"), dark() ? QStringLiteral("#232838") : QStringLiteral("#ffffff")); }
    QString card() const { return token(QStringLiteral("card"), dark() ? QStringLiteral("#2a3042") : QStringLiteral("#ffffff")); }
    QString textColor() const { return token(QStringLiteral("text"), dark() ? QStringLiteral("#f2f4f8") : QStringLiteral("#1c2030")); }
    QString subtext() const { return token(QStringLiteral("subtext"), dark() ? QStringLiteral("#a8b0c3") : QStringLiteral("#5d6475")); }
    QString border() const { return token(QStringLiteral("border"), dark() ? QStringLiteral("#3a4257") : QStringLiteral("#d5dae5")); }
    QString accent() const { return token(QStringLiteral("accent"), dark() ? QStringLiteral("#6c8cff") : QStringLiteral("#2f6fed")); }
    QString accentText() const { return token(QStringLiteral("accent_text"), QStringLiteral("#ffffff")); }
    QString selectedBg() const { return token(QStringLiteral("selected_bg"), dark() ? QStringLiteral("#33405f") : QStringLiteral("#dbe6ff")); }
    QString selectedText() const { return token(QStringLiteral("selected_text"), textColor()); }
    QString preeditBg() const { return token(QStringLiteral("preedit_bg"), dark() ? QStringLiteral("#262d3f") : QStringLiteral("#eef2fb")); }
    QString preeditText() const { return token(QStringLiteral("preedit_text"), textColor()); }
    QString danger() const { return token(QStringLiteral("error"), QStringLiteral("#e5534b")); }
    QString warning() const { return token(QStringLiteral("warning"), QStringLiteral("#d99a2b")); }
    QString success() const { return token(QStringLiteral("success"), QStringLiteral("#3fb27f")); }
    QString muted() const { return token(QStringLiteral("muted"), subtext()); }
    QString token(const QString &key, const QString &fallback) const;

    QVariantList themes() const { return m_themes; }
    QVariantMap activeTheme() const { return m_active; }
    QString activeId() const { return m_activeId; }
    QStringList searchDirs() const { return m_searchDirs; }
    QStringList warnings() const { return m_warnings; }

    Q_INVOKABLE void reload();
    Q_INVOKABLE QVariantMap theme(const QString &id) const;
    Q_INVOKABLE void setActiveTheme(const QString &id);
    Q_INVOKABLE void setDarkMode(bool dark);

signals:
    void themesChanged();
    void activeThemeChanged();
    void uiModeChanged();

private:
    QVariantMap themeToMap(const QString &id, const QJsonObject &raw, const QString &path) const;
    QVariantMap uiColors() const;

    QStringList m_searchDirs;
    QVariantList m_themes;
    QVariantMap m_active;
    QString m_activeId;
    QStringList m_warnings;
    bool m_darkMode = false;
};
