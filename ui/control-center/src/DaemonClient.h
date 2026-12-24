#pragma once

#include <QByteArray>
#include <QJsonObject>
#include <QLocalSocket>
#include <QMap>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QVariantList>
#include <QVariantMap>

class QProcess;
class QTimer;

// Control-plane client for the cyime daemon: length-prefixed JSON frames over the
// Unix socket at XdgPaths::control_socket(). Requests are synchronous (nested
// QEventLoop + timeout) because the control center has no streaming traffic.
// Also hosts the `cyime --json ...` CLI fallback with synchronous and async paths.
class DaemonClient : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool connected READ connected NOTIFY connectedChanged)
    Q_PROPERTY(QString mode READ mode NOTIFY modeChanged)
    Q_PROPERTY(QString modeLabel READ modeLabel NOTIFY modeChanged)
    Q_PROPERTY(QString socketPath READ socketPath CONSTANT)
    Q_PROPERTY(QString lastError READ lastError NOTIFY lastErrorChanged)
    Q_PROPERTY(bool cliAvailable READ cliAvailable NOTIFY modeChanged)
    Q_PROPERTY(QString serverVersion READ serverVersion NOTIFY connectedChanged)
    Q_PROPERTY(QString serverInfo READ serverHelloInfo NOTIFY connectedChanged)

public:
    explicit DaemonClient(QObject *parent = nullptr);

    bool connected() const { return m_connected; }
    QString mode() const { return m_mode; }
    QString modeLabel() const;
    QString socketPath() const { return m_socketPath; }
    QString lastError() const { return m_lastError; }
    QString serverVersion() const { return m_serverVersion; }
    QString serverHelloInfo() const;

    // C++ API. Returns {"ok":true,"payload":{...}} or
    // {"ok":false,"code":"...","message":"...","transport":bool}.
    QJsonObject request(const QJsonObject &req, int timeoutMs = 3000);
    QJsonObject callCliJson(const QStringList &args, int timeoutMs = 15000);

    Q_INVOKABLE QVariantMap requestMap(const QVariantMap &req, int timeoutMs);
    Q_INVOKABLE QVariantMap call(const QString &type, const QVariantMap &fields, int timeoutMs);
    Q_INVOKABLE QVariantMap callCli(const QVariantList &args, int timeoutMs);
    Q_INVOKABLE void runCliAsync(const QString &requestId, const QVariantList &args, int timeoutMs);
    Q_INVOKABLE void runRequestAsync(const QString &requestId, const QVariantMap &req, int timeoutMs);
    Q_INVOKABLE QVariantMap ping();
    Q_INVOKABLE QVariantMap paths() const;
    Q_INVOKABLE QString cliPath() const;
    Q_INVOKABLE bool cliAvailable() const;
    Q_INVOKABLE void reconnect();
    Q_INVOKABLE bool ensureConnected();

signals:
    void connectedChanged();
    void modeChanged();
    void reconnected();
    void errorOccurred(const QString &message);
    void lastErrorChanged();
    void cliFinished(const QString &requestId, int exitCode, const QString &output, const QVariantMap &result);
    void requestFinished(const QString &requestId, const QVariantMap &result);

private:
    bool tryConnect(int handshakeTimeoutMs = 3000);
    bool writeFrame(const QJsonObject &obj);
    bool readFrame(QJsonObject &out, int timeoutMs);
    bool tryTakeFrame(QByteArray &out);
    void markDisconnected(const QString &why);
    void setLastError(const QString &message);
    QString cliProgram() const;
    QJsonObject normalizeResponse(const QJsonObject &resp) const;
    QJsonObject parseCliOutput(int exitCode, const QByteArray &out, const QByteArray &err) const;

    QLocalSocket *m_socket = nullptr;
    QByteArray m_rx;
    bool m_connected = false;
    QString m_serverVersion;
    QStringList m_serverCapabilities;
    QString m_socketPath;
    QString m_mode = QStringLiteral("offline");
    QString m_lastError;
    QTimer *m_keepAlive = nullptr;
    QTimer *m_reconnect = nullptr;
    bool m_inRequest = false;
    QMap<QString, QProcess *> m_pendingCli;
};

static inline QVariantMap toVariantMap(const QJsonObject &obj)
{
    return obj.toVariantMap();
}
