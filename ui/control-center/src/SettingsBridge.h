#pragma once

#include <QJsonObject>
#include <QObject>
#include <QString>
#include <QVariant>
#include <QVariantMap>

class DaemonClient;

// Full default Config, mirroring cyime_protocol::settings::Config::default().
QJsonObject cyimeDefaultConfig();

// Holds a draft copy of the daemon Config. QML reads flat dotted-path values via
// `fields` (e.g. fields["keymap.voice_trigger"]) and writes through set(); apply()
// sends SetConfig (with a PatchConfig diff fallback) or falls back to `cyime config set`.
class SettingsBridge : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QVariantMap fields READ fields NOTIFY configChanged)
    Q_PROPERTY(QVariantMap config READ configMap NOTIFY configChanged)
    Q_PROPERTY(bool dirty READ dirty NOTIFY dirtyChanged)
    Q_PROPERTY(QString source READ source NOTIFY statusChanged)
    Q_PROPERTY(QString sourceLabel READ sourceLabel NOTIFY statusChanged)
    Q_PROPERTY(QString lastError READ lastError NOTIFY statusChanged)

public:
    explicit SettingsBridge(DaemonClient *daemon, QObject *parent = nullptr);

    QVariantMap fields() const { return m_fields; }
    QVariantMap configMap() const { return m_config.toVariantMap(); }
    QJsonObject configObject() const { return m_config; }
    bool dirty() const { return m_dirty; }
    QString source() const { return m_source; }
    QString sourceLabel() const;
    QString lastError() const { return m_lastError; }

    Q_INVOKABLE QVariant get(const QString &path) const;
    Q_INVOKABLE void set(const QString &path, const QVariant &value);
    Q_INVOKABLE QVariantMap apply();
    Q_INVOKABLE void resetDefault();
    Q_INVOKABLE QVariantMap refresh();
    Q_INVOKABLE QVariantMap discard();
    Q_INVOKABLE QVariantMap setSchema(const QString &id);
    Q_INVOKABLE QVariantMap listSchemas();

signals:
    void configChanged();
    void dirtyChanged();
    void statusChanged();
    void draftReloaded();

private:
    void recomputeFields();
    void setLoadedConfig(const QJsonObject &loaded, const QString &source);
    void adoptAppliedConfig(const QJsonObject &payload);

    DaemonClient *m_daemon = nullptr;
    QJsonObject m_config;
    QJsonObject m_base;
    QVariantMap m_fields;
    QString m_source = QStringLiteral("defaults");
    QString m_lastError;
    bool m_dirty = false;
};
