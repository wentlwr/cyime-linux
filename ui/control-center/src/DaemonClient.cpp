#include "DaemonClient.h"

#include "Paths.h"

#include <QDeadlineTimer>
#include <QEventLoop>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonParseError>
#include <QPointer>
#include <QProcess>
#include <QRunnable>
#include <QStandardPaths>
#include <QThreadPool>
#include <QTimer>
#include <QUuid>

#include <cerrno>
#include <chrono>
#include <cstddef>
#include <cstring>
#include <fcntl.h>
#include <poll.h>
#include <memory>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

namespace {

constexpr int kProtocolVersion = 5;
constexpr int kMaxFrameBytes = 32 * 1024 * 1024;
const char kVersion[] = "1.16.13";

QStringList variantToStringList(const QVariantList &args)
{
    QStringList out;
    out.reserve(args.size());
    for (const QVariant &v : args) {
        out << v.toString();
    }
    return out;
}

bool parseJsonValue(const QByteArray &text, QJsonValue &out)
{
    const QByteArray trimmed = text.trimmed();
    if (trimmed.isEmpty()) {
        return false;
    }
    QJsonParseError err;
    QJsonDocument doc = QJsonDocument::fromJson(trimmed, &err);
    if (err.error == QJsonParseError::NoError) {
        if (doc.isObject()) {
            out = doc.object();
            return true;
        }
        if (doc.isArray()) {
            out = doc.array();
            return true;
        }
    }
    // Scalar JSON values (e.g. `config get appearance.theme`) are not valid
    // top-level documents; retry wrapped in an array.
    QJsonParseError scalarErr;
    QJsonDocument scalarDoc = QJsonDocument::fromJson("[" + trimmed + "]", &scalarErr);
    if (scalarErr.error == QJsonParseError::NoError && scalarDoc.isArray() && scalarDoc.array().size() == 1) {
        out = scalarDoc.array().at(0);
        return true;
    }
    const int objPos = trimmed.indexOf('{');
    const int arrPos = trimmed.indexOf('[');
    int start = -1;
    if (objPos >= 0 && arrPos >= 0) start = qMin(objPos, arrPos);
    else start = qMax(objPos, arrPos);
    if (start < 0) {
        return false;
    }
    const char open = trimmed.at(start);
    const char close = open == '{' ? '}' : ']';
    const int end = trimmed.lastIndexOf(close);
    if (end <= start) {
        return false;
    }
    QJsonParseError err2;
    QJsonDocument doc2 = QJsonDocument::fromJson(trimmed.mid(start, end - start + 1), &err2);
    if (err2.error != QJsonParseError::NoError) {
        return false;
    }
    if (doc2.isObject()) {
        out = doc2.object();
        return true;
    }
    if (doc2.isArray()) {
        out = doc2.array();
        return true;
    }
    return false;
}


QJsonObject controlTransportError(const QString &code, const QString &message)
{
    QJsonObject out;
    out.insert(QStringLiteral("ok"), false);
    out.insert(QStringLiteral("code"), code);
    out.insert(QStringLiteral("message"), message);
    out.insert(QStringLiteral("transport"), true);
    return out;
}

QJsonObject normalizeControlResponse(const QJsonObject &resp)
{
    const QString type = resp.value(QStringLiteral("type")).toString();
    if (type == QLatin1String("ok")) {
        QJsonObject out;
        out.insert(QStringLiteral("ok"), true);
        out.insert(QStringLiteral("payload"), resp.value(QStringLiteral("payload")).toObject());
        out.insert(QStringLiteral("transport"), false);
        return out;
    }
    if (type == QLatin1String("err")) {
        QJsonObject out;
        out.insert(QStringLiteral("ok"), false);
        out.insert(QStringLiteral("code"), resp.value(QStringLiteral("code")).toString(QStringLiteral("internal_error")));
        out.insert(QStringLiteral("message"), resp.value(QStringLiteral("message")).toString(QStringLiteral("守护进程返回错误")));
        out.insert(QStringLiteral("transport"), false);
        return out;
    }
    return controlTransportError(QStringLiteral("transport"), QStringLiteral("守护进程返回了无法识别的响应"));
}

// Runs on a thread-pool thread: connects, handshakes and performs one request
// without touching the GUI thread's persistent QLocalSocket.
QJsonObject performDaemonRequest(const QString &socketPath, const QJsonObject &req, int timeoutMs)
{
    using Clock = std::chrono::steady_clock;
    const auto deadline = Clock::now() + std::chrono::milliseconds(qMax(1, timeoutMs));
    const QByteArray pathBytes = QFile::encodeName(socketPath);
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    if (pathBytes.isEmpty() || pathBytes.size() >= static_cast<int>(sizeof(addr.sun_path))) {
        return controlTransportError(QStringLiteral("transport"),
                                     QStringLiteral("守护进程套接字路径无效或过长：%1").arg(socketPath));
    }
    std::memcpy(addr.sun_path, pathBytes.constData(), static_cast<size_t>(pathBytes.size()) + 1);
    const int fd = ::socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (fd < 0) {
        return controlTransportError(QStringLiteral("transport"),
                                     QStringLiteral("创建 Unix 套接字失败：%1")
                                         .arg(QString::fromLocal8Bit(std::strerror(errno))));
    }
    struct Closer {
        int fd;
        ~Closer() { ::close(fd); }
    } closer{fd};

    auto remainingMs = [&deadline]() -> int {
        const auto left = std::chrono::duration_cast<std::chrono::milliseconds>(deadline - Clock::now()).count();
        return left > 0 ? static_cast<int>(qMin<qint64>(left, 0x7fffffff)) : 0;
    };
    auto waitFd = [&](short events) -> bool {
        for (;;) {
            if (remainingMs() <= 0) {
                return false;
            }
            pollfd pfd{fd, events, 0};
            const int r = ::poll(&pfd, 1, remainingMs());
            if (r > 0) {
                return (pfd.revents & events) != 0;
            }
            if (r < 0 && errno != EINTR) {
                return false;
            }
        }
    };
    auto sendAll = [&](const char *data, qsizetype size) -> bool {
        qsizetype off = 0;
        while (off < size) {
            const ssize_t n = ::send(fd, data + off, static_cast<size_t>(size - off), MSG_NOSIGNAL);
            if (n > 0) {
                off += n;
                continue;
            }
            if (n < 0 && errno == EINTR) {
                continue;
            }
            if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
                if (!waitFd(POLLOUT)) {
                    return false;
                }
                continue;
            }
            return false;
        }
        return true;
    };
    auto recvAll = [&](char *data, qsizetype size) -> bool {
        qsizetype off = 0;
        while (off < size) {
            const ssize_t n = ::recv(fd, data + off, static_cast<size_t>(size - off), 0);
            if (n > 0) {
                off += n;
                continue;
            }
            if (n == 0) {
                return false;
            }
            if (errno == EINTR) {
                continue;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                if (!waitFd(POLLIN)) {
                    return false;
                }
                continue;
            }
            return false;
        }
        return true;
    };
    auto sendJson = [&](const QJsonObject &obj) -> bool {
        const QByteArray payload = QJsonDocument(obj).toJson(QJsonDocument::Compact);
        if (payload.size() > kMaxFrameBytes) {
            return false;
        }
        const quint32 len = static_cast<quint32>(payload.size());
        QByteArray frame(4, '\0');
        frame[0] = static_cast<char>((len >> 24) & 0xff);
        frame[1] = static_cast<char>((len >> 16) & 0xff);
        frame[2] = static_cast<char>((len >> 8) & 0xff);
        frame[3] = static_cast<char>(len & 0xff);
        frame.append(payload);
        return sendAll(frame.constData(), frame.size());
    };
    auto readJson = [&](QJsonObject &out) -> bool {
        char header[4];
        if (!recvAll(header, 4)) {
            return false;
        }
        const quint32 len = (static_cast<quint32>(static_cast<quint8>(header[0])) << 24)
                          | (static_cast<quint32>(static_cast<quint8>(header[1])) << 16)
                          | (static_cast<quint32>(static_cast<quint8>(header[2])) << 8)
                          | static_cast<quint32>(static_cast<quint8>(header[3]));
        if (len > static_cast<quint32>(kMaxFrameBytes)) {
            return false;
        }
        QByteArray body(static_cast<qsizetype>(len), '\0');
        if (len > 0 && !recvAll(body.data(), body.size())) {
            return false;
        }
        QJsonParseError err;
        const QJsonDocument doc = QJsonDocument::fromJson(body, &err);
        if (err.error != QJsonParseError::NoError || !doc.isObject()) {
            return false;
        }
        out = doc.object();
        return true;
    };

    const socklen_t addrLen = static_cast<socklen_t>(offsetof(sockaddr_un, sun_path) + pathBytes.size() + 1);
    int rc = ::connect(fd, reinterpret_cast<const sockaddr *>(&addr), addrLen);
    if (rc < 0 && errno == EINPROGRESS) {
        if (!waitFd(POLLOUT)) {
            return controlTransportError(QStringLiteral("timeout"), QStringLiteral("连接守护进程超时"));
        }
        int soErr = 0;
        socklen_t soLen = sizeof(soErr);
        if (::getsockopt(fd, SOL_SOCKET, SO_ERROR, &soErr, &soLen) < 0 || soErr != 0) {
            rc = -1;
            errno = soErr != 0 ? soErr : errno;
        } else {
            rc = 0;
        }
    }
    if (rc < 0) {
        return controlTransportError(QStringLiteral("transport"),
                                     QStringLiteral("无法连接守护进程（套接字 %1）：%2")
                                         .arg(socketPath, QString::fromLocal8Bit(std::strerror(errno))));
    }

    QJsonObject hello;
    hello.insert(QStringLiteral("protocol_version"), kProtocolVersion);
    hello.insert(QStringLiteral("component"), QStringLiteral("cyime-control-center"));
    hello.insert(QStringLiteral("version"), QString::fromLatin1(kVersion));
    hello.insert(QStringLiteral("capabilities"), QJsonArray());
    hello.insert(QStringLiteral("pid"), static_cast<qint64>(::getpid()));
    if (!sendJson(hello)) {
        return controlTransportError(QStringLiteral("timeout"), QStringLiteral("向守护进程发送握手失败"));
    }
    QJsonObject welcome;
    if (!readJson(welcome)) {
        return controlTransportError(QStringLiteral("timeout"),
                                     QStringLiteral("等待守护进程握手响应超时或连接中断"));
    }
    if (!welcome.value(QStringLiteral("accepted")).toBool(false)) {
        const QString msg = welcome.value(QStringLiteral("message")).toString();
        return controlTransportError(QStringLiteral("transport"),
                                     QStringLiteral("守护进程拒绝握手：%1")
                                         .arg(msg.isEmpty() ? QStringLiteral("协议版本不匹配") : msg));
    }
    if (welcome.value(QStringLiteral("protocol_version")).toInt(-1) != kProtocolVersion) {
        return controlTransportError(QStringLiteral("transport"),
                                     QStringLiteral("守护进程协议版本不匹配（期望 %1，实际 %2）")
                                         .arg(kProtocolVersion)
                                         .arg(welcome.value(QStringLiteral("protocol_version")).toInt(-1)));
    }
    if (!sendJson(req)) {
        return controlTransportError(QStringLiteral("timeout"), QStringLiteral("向守护进程发送请求失败"));
    }
    QJsonObject resp;
    if (!readJson(resp)) {
        const QString why = remainingMs() <= 0
                                ? QStringLiteral("等待守护进程响应超时（%1 ms）").arg(timeoutMs)
                                : QStringLiteral("等待守护进程响应时连接中断");
        return controlTransportError(QStringLiteral("timeout"), why);
    }
    return normalizeControlResponse(resp);
}
} // namespace

DaemonClient::DaemonClient(QObject *parent)
    : QObject(parent)
    , m_socket(new QLocalSocket(this))
{
    m_socketPath = cyimeResolvePaths().controlSocket;
    m_mode = cliAvailable() ? QStringLiteral("cli") : QStringLiteral("offline");

    m_keepAlive = new QTimer(this);
    m_keepAlive->setInterval(20000);
    connect(m_keepAlive, &QTimer::timeout, this, [this]() {
        // 服务端空闲 60 秒会关闭连接；在两次请求之间发送 ping 保活。
        if (!m_connected || m_inRequest || m_socket->state() != QLocalSocket::ConnectedState) {
            return;
        }
        request(QJsonObject{{QStringLiteral("type"), QStringLiteral("ping")}}, 3000);
    });

    // 守护进程可能晚于控制中心启动（或在升级后重启），未连接时定时重试，
    // 避免界面一直停在离线/CLI 回退状态。
    m_reconnect = new QTimer(this);
    m_reconnect->setInterval(2000);
    connect(m_reconnect, &QTimer::timeout, this, [this]() {
        if (m_connected || m_inRequest) {
            return;
        }
        // A stale or unrelated local process may accept the socket but never answer
        // the protocol handshake. Keep reconnect attempts bounded on the GUI thread.
        if (tryConnect(100)) {
            emit reconnected();
        }
    });
    m_reconnect->start();

    connect(m_socket, &QLocalSocket::disconnected, this, [this]() {
        if (!m_connected) {
            return;
        }
        markDisconnected(QStringLiteral("守护进程连接已断开"));
        emit errorOccurred(m_lastError);
    });
}

QString DaemonClient::modeLabel() const
{
    if (m_mode == QLatin1String("daemon")) {
        return QStringLiteral("守护进程已连接");
    }
    if (m_mode == QLatin1String("cli")) {
        return QStringLiteral("CLI 回退模式（守护进程未连接）");
    }
    return QStringLiteral("离线模式（守护进程未连接）");
}

QString DaemonClient::serverHelloInfo() const
{
    if (m_serverVersion.isEmpty() && m_serverCapabilities.isEmpty()) {
        return QString();
    }
    return QStringLiteral("服务端 %1 · 能力：%2")
        .arg(m_serverVersion.isEmpty() ? QStringLiteral("未知版本") : m_serverVersion,
             m_serverCapabilities.isEmpty() ? QStringLiteral("（未声明）") : m_serverCapabilities.join(QStringLiteral(", ")));
}

void DaemonClient::setLastError(const QString &message)
{
    if (m_lastError == message) {
        return;
    }
    m_lastError = message;
    emit lastErrorChanged();
}

void DaemonClient::markDisconnected(const QString &why)
{
    const bool was = m_connected;
    m_connected = false;
    if (m_keepAlive) {
        m_keepAlive->stop();
    }
    m_rx.clear();
    if (m_socket->state() != QLocalSocket::UnconnectedState) {
        m_socket->abort();
    }
    m_mode = cliAvailable() ? QStringLiteral("cli") : QStringLiteral("offline");
    if (m_reconnect && !m_reconnect->isActive()) {
        m_reconnect->start();
    }
    setLastError(why);
    if (was) {
        emit connectedChanged();
    }
    emit modeChanged();
}

bool DaemonClient::writeFrame(const QJsonObject &obj)
{
    const QByteArray payload = QJsonDocument(obj).toJson(QJsonDocument::Compact);
    if (payload.size() > kMaxFrameBytes) {
        return false;
    }
    const quint32 len = static_cast<quint32>(payload.size());
    QByteArray frame(4, '\0');
    frame[0] = static_cast<char>((len >> 24) & 0xff);
    frame[1] = static_cast<char>((len >> 16) & 0xff);
    frame[2] = static_cast<char>((len >> 8) & 0xff);
    frame[3] = static_cast<char>(len & 0xff);
    frame.append(payload);
    if (m_socket->write(frame) != frame.size()) {
        return false;
    }
    if (m_socket->bytesToWrite() > 0 && !m_socket->waitForBytesWritten(1500)) {
        return false;
    }
    return true;
}

bool DaemonClient::tryTakeFrame(QByteArray &out)
{
    if (m_rx.size() < 4) {
        return false;
    }
    const quint32 len = (static_cast<quint32>(static_cast<quint8>(m_rx.at(0))) << 24)
                      | (static_cast<quint32>(static_cast<quint8>(m_rx.at(1))) << 16)
                      | (static_cast<quint32>(static_cast<quint8>(m_rx.at(2))) << 8)
                      | static_cast<quint32>(static_cast<quint8>(m_rx.at(3)));
    if (len > static_cast<quint32>(kMaxFrameBytes)) {
        markDisconnected(QStringLiteral("守护进程发送了超大帧（%1 字节）").arg(len));
        return false;
    }
    if (static_cast<quint32>(m_rx.size()) < 4u + len) {
        return false;
    }
    out = m_rx.mid(4, static_cast<int>(len));
    m_rx.remove(0, 4 + static_cast<int>(len));
    return true;
}

bool DaemonClient::readFrame(QJsonObject &out, int timeoutMs)
{
    QByteArray bytes;
    QDeadlineTimer deadline(qMax(1, timeoutMs));
    for (;;) {
        if (tryTakeFrame(bytes)) {
            break;
        }
        if (m_socket->state() != QLocalSocket::ConnectedState) {
            // A disconnect may still leave buffered bytes readable.
            if (m_socket->bytesAvailable() > 0) {
                m_rx.append(m_socket->readAll());
                continue;
            }
            return false;
        }
        if (m_socket->bytesAvailable() > 0) {
            m_rx.append(m_socket->readAll());
            continue;
        }
        if (deadline.hasExpired()) {
            return false;
        }
        QEventLoop loop;
        QTimer timer;
        timer.setSingleShot(true);
        bool timedOut = false;
        connect(&timer, &QTimer::timeout, &loop, [&loop, &timedOut]() {
            timedOut = true;
            loop.quit();
        });
        const QMetaObject::Connection c1 = connect(m_socket, &QLocalSocket::readyRead, &loop, &QEventLoop::quit);
        const QMetaObject::Connection c2 = connect(m_socket, &QLocalSocket::disconnected, &loop, &QEventLoop::quit);
        timer.start(static_cast<int>(qMax<qint64>(1, deadline.remainingTime())));
        loop.exec();
        disconnect(c1);
        disconnect(c2);
        m_rx.append(m_socket->readAll());
        if (tryTakeFrame(bytes)) {
            break;
        }
        if (timedOut) {
            return false;
        }
    }
    QJsonParseError err;
    const QJsonDocument doc = QJsonDocument::fromJson(bytes, &err);
    if (err.error != QJsonParseError::NoError || !doc.isObject()) {
        return false;
    }
    out = doc.object();
    return true;
}

bool DaemonClient::tryConnect(int handshakeTimeoutMs)
{
    if (m_connected && m_socket->state() == QLocalSocket::ConnectedState) {
        return true;
    }
    if (m_socket->state() != QLocalSocket::UnconnectedState) {
        m_socket->abort();
    }
    m_rx.clear();
    auto fail = [this](const QString &message) {
        markDisconnected(message);
        emit errorOccurred(m_lastError);
        return false;
    };

    // Qt 6.12 的 QLocalSocket::connectToServer(QString) 拒绝含路径分隔符的套接字名
    // （报 “Invalid name”），因此直接建 POSIX Unix 域连接，再交给 QLocalSocket 读写。
    const QByteArray pathBytes = QFile::encodeName(m_socketPath);
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    if (pathBytes.isEmpty() || pathBytes.size() >= static_cast<int>(sizeof(addr.sun_path))) {
        return fail(QStringLiteral("守护进程套接字路径无效或过长：%1").arg(m_socketPath));
    }
    std::memcpy(addr.sun_path, pathBytes.constData(), static_cast<size_t>(pathBytes.size()) + 1);
    const int fd = ::socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) {
        return fail(QStringLiteral("创建 Unix 套接字失败：%1").arg(QString::fromLocal8Bit(std::strerror(errno))));
    }
    const socklen_t addrLen = static_cast<socklen_t>(offsetof(sockaddr_un, sun_path) + pathBytes.size() + 1);
    int rc = 0;
    do {
        rc = ::connect(fd, reinterpret_cast<const sockaddr *>(&addr), addrLen);
    } while (rc < 0 && errno == EINTR);
    if (rc < 0) {
        const int err = errno;
        ::close(fd);
        return fail(QStringLiteral("无法连接守护进程（套接字 %1）：%2")
                        .arg(m_socketPath, QString::fromLocal8Bit(std::strerror(err))));
    }
    if (!m_socket->setSocketDescriptor(fd, QLocalSocket::ConnectedState, QIODevice::ReadWrite)) {
        ::close(fd);
        return fail(QStringLiteral("接管守护进程套接字失败：%1").arg(m_socket->errorString()));
    }

    QJsonObject hello;
    hello.insert(QStringLiteral("protocol_version"), kProtocolVersion);
    hello.insert(QStringLiteral("component"), QStringLiteral("cyime-control-center"));
    hello.insert(QStringLiteral("version"), QString::fromLatin1(kVersion));
    hello.insert(QStringLiteral("capabilities"), QJsonArray());
    hello.insert(QStringLiteral("pid"), static_cast<qint64>(::getpid()));
    if (!writeFrame(hello)) {
        return fail(QStringLiteral("向守护进程发送握手失败"));
    }
    QJsonObject welcome;
    if (!readFrame(welcome, handshakeTimeoutMs)) {
        return fail(QStringLiteral("等待守护进程握手响应超时或连接中断"));
    }
    if (!welcome.value(QStringLiteral("accepted")).toBool(false)) {
        const QString msg = welcome.value(QStringLiteral("message")).toString();
        return fail(QStringLiteral("守护进程拒绝握手：%1").arg(msg.isEmpty() ? QStringLiteral("协议版本不匹配") : msg));
    }
    if (welcome.value(QStringLiteral("protocol_version")).toInt(-1) != kProtocolVersion) {
        return fail(QStringLiteral("守护进程协议版本不匹配（期望 %1，实际 %2）")
                        .arg(kProtocolVersion)
                        .arg(welcome.value(QStringLiteral("protocol_version")).toInt(-1)));
    }
    m_serverVersion = welcome.value(QStringLiteral("server_version")).toString();
    m_serverCapabilities.clear();
    const QJsonArray caps = welcome.value(QStringLiteral("capabilities")).toArray();
    for (const QJsonValue &v : caps) {
        m_serverCapabilities << v.toString();
    }
    m_connected = true;
    m_mode = QStringLiteral("daemon");
    setLastError(QString());
    if (m_reconnect) {
        m_reconnect->stop();
    }
    m_keepAlive->start();
    emit connectedChanged();
    emit modeChanged();
    return true;
}

bool DaemonClient::ensureConnected()
{
    if (m_connected && m_socket->state() == QLocalSocket::ConnectedState) {
        return true;
    }
    return tryConnect();
}

void DaemonClient::reconnect()
{
    if (m_inRequest) {
        return;
    }
    if (m_socket->state() != QLocalSocket::UnconnectedState) {
        m_socket->abort();
    }
    const bool was = m_connected;
    m_connected = false;
    m_rx.clear();
    m_mode = cliAvailable() ? QStringLiteral("cli") : QStringLiteral("offline");
    emit modeChanged();
    if (was) {
        emit connectedChanged();
    }
    ensureConnected();
}

QJsonObject DaemonClient::normalizeResponse(const QJsonObject &resp) const
{
    const QString type = resp.value(QStringLiteral("type")).toString();
    if (type == QLatin1String("ok")) {
        QJsonObject out;
        out.insert(QStringLiteral("ok"), true);
        out.insert(QStringLiteral("payload"), resp.value(QStringLiteral("payload")).toObject());
        out.insert(QStringLiteral("transport"), false);
        return out;
    }
    if (type == QLatin1String("err")) {
        QJsonObject out;
        out.insert(QStringLiteral("ok"), false);
        out.insert(QStringLiteral("code"), resp.value(QStringLiteral("code")).toString(QStringLiteral("internal_error")));
        out.insert(QStringLiteral("message"), resp.value(QStringLiteral("message")).toString(QStringLiteral("守护进程返回错误")));
        out.insert(QStringLiteral("transport"), false);
        return out;
    }
    QJsonObject out;
    out.insert(QStringLiteral("ok"), false);
    out.insert(QStringLiteral("code"), QStringLiteral("transport"));
    out.insert(QStringLiteral("message"), QStringLiteral("守护进程返回了无法识别的响应"));
    out.insert(QStringLiteral("transport"), true);
    return out;
}

QJsonObject DaemonClient::request(const QJsonObject &req, int timeoutMs)
{
    if (m_inRequest) {
        QJsonObject out;
        out.insert(QStringLiteral("ok"), false);
        out.insert(QStringLiteral("code"), QStringLiteral("busy"));
        out.insert(QStringLiteral("message"), QStringLiteral("另一个请求仍在等待守护进程响应"));
        out.insert(QStringLiteral("transport"), false);
        return out;
    }
    struct BusyGuard {
        bool &flag;
        explicit BusyGuard(bool &f) : flag(f) { flag = true; }
        ~BusyGuard() { flag = false; }
    } busy(m_inRequest);
    auto transportError = [this](const QString &code, const QString &message) {
        QJsonObject out;
        out.insert(QStringLiteral("ok"), false);
        out.insert(QStringLiteral("code"), code);
        out.insert(QStringLiteral("message"), message.isEmpty() ? m_lastError : message);
        out.insert(QStringLiteral("transport"), true);
        return out;
    };
    if (!ensureConnected()) {
        return transportError(QStringLiteral("transport"),
                              m_lastError.isEmpty() ? QStringLiteral("守护进程未连接") : m_lastError);
    }
    if (!writeFrame(req)) {
        markDisconnected(QStringLiteral("向守护进程发送请求失败"));
        emit errorOccurred(m_lastError);
        return transportError(QStringLiteral("transport"), QString());
    }
    QJsonObject resp;
    if (!readFrame(resp, timeoutMs)) {
        const bool stillConnected = m_socket->state() == QLocalSocket::ConnectedState;
        const QString why = stillConnected
            ? QStringLiteral("等待守护进程响应超时（%1 ms）").arg(timeoutMs)
            : QStringLiteral("等待守护进程响应时连接中断");
        // A timed-out response would desync a reused socket; drop the connection.
        markDisconnected(why);
        emit errorOccurred(why);
        return transportError(QStringLiteral("timeout"), why);
    }
    return normalizeResponse(resp);
}

QVariantMap DaemonClient::requestMap(const QVariantMap &req, int timeoutMs)
{
    return request(QJsonObject::fromVariantMap(req), timeoutMs).toVariantMap();
}

void DaemonClient::runRequestAsync(const QString &requestId, const QVariantMap &req, int timeoutMs)
{
    const QString socketPath = m_socketPath;
    const QJsonObject requestObj = QJsonObject::fromVariantMap(req);
    QPointer<DaemonClient> self(this);
    QThreadPool::globalInstance()->start(QRunnable::create(
        [self, requestId, socketPath, requestObj, timeoutMs]() {
            const QVariantMap result = performDaemonRequest(socketPath, requestObj, timeoutMs).toVariantMap();
            if (!self) {
                return;
            }
            QMetaObject::invokeMethod(
                self.data(),
                [self, requestId, result]() {
                    if (self) {
                        emit self->requestFinished(requestId, result);
                    }
                },
                Qt::QueuedConnection);
        }));
}

QVariantMap DaemonClient::call(const QString &type, const QVariantMap &fields, int timeoutMs)
{
    QJsonObject req = QJsonObject::fromVariantMap(fields);
    req.insert(QStringLiteral("type"), type);
    return request(req, timeoutMs).toVariantMap();
}

QVariantMap DaemonClient::ping()
{
    return request(QJsonObject{{QStringLiteral("type"), QStringLiteral("ping")}}, 3000).toVariantMap();
}

QString DaemonClient::cliProgram() const
{
    const QString override = qEnvironmentVariable("CYIME_BIN").trimmed();
    return override.isEmpty() ? QStringLiteral("cyime") : override;
}

QString DaemonClient::cliPath() const
{
    const QString program = cliProgram();
    if (program.contains(QLatin1Char('/'))) {
        return QFileInfo(program).isExecutable() ? QFileInfo(program).absoluteFilePath() : QString();
    }
    return QStandardPaths::findExecutable(program);
}

bool DaemonClient::cliAvailable() const
{
    const QString program = cliProgram();
    if (program.contains(QLatin1Char('/'))) {
        return QFileInfo(program).isExecutable();
    }
    return !QStandardPaths::findExecutable(program).isEmpty();
}

QJsonObject DaemonClient::parseCliOutput(int exitCode, const QByteArray &out, const QByteArray &err) const
{
    const QString raw = QString::fromUtf8(out).trimmed();
    const QString errText = QString::fromUtf8(err).trimmed();
    auto errorObject = [&](const QString &code, const QString &message, const QJsonValue &data = QJsonValue()) {
        QJsonObject o;
        o.insert(QStringLiteral("ok"), false);
        o.insert(QStringLiteral("code"), code);
        o.insert(QStringLiteral("message"), message);
        o.insert(QStringLiteral("raw"), raw + (errText.isEmpty() ? QString() : QStringLiteral("\n[stderr]\n") + errText));
        o.insert(QStringLiteral("exit_code"), exitCode);
        if (!data.isUndefined()) {
            o.insert(QStringLiteral("data"), data);
        }
        return o;
    };

    QJsonValue value;
    bool parsed = parseJsonValue(out, value);
    if (!parsed) {
        // Tolerate stray log lines: try each non-empty line from the end.
        const QList<QByteArray> lines = out.trimmed().split('\n');
        for (int i = lines.size() - 1; i >= 0 && !parsed; --i) {
            parsed = parseJsonValue(lines.at(i).trimmed(), value);
        }
    }
    if (!parsed) {
        if (exitCode == 0) {
            QJsonObject o;
            o.insert(QStringLiteral("ok"), true);
            o.insert(QStringLiteral("data"), raw);
            o.insert(QStringLiteral("raw"), raw);
            o.insert(QStringLiteral("exit_code"), exitCode);
            return o;
        }
        const QString message = !errText.isEmpty() ? errText : (!raw.isEmpty() ? raw : QStringLiteral("cyime 退出码 %1").arg(exitCode));
        return errorObject(QStringLiteral("cli_error"), message);
    }

    if (value.isObject()) {
        const QJsonObject obj = value.toObject();
        if (obj.contains(QStringLiteral("ok")) && obj.value(QStringLiteral("ok")).isBool()) {
            if (obj.value(QStringLiteral("ok")).toBool()) {
                QJsonObject o;
                o.insert(QStringLiteral("ok"), true);
                o.insert(QStringLiteral("data"), obj.contains(QStringLiteral("data")) ? obj.value(QStringLiteral("data")) : QJsonValue(obj));
                o.insert(QStringLiteral("raw"), raw);
                o.insert(QStringLiteral("exit_code"), exitCode);
                return o;
            }
            const QString message = obj.value(QStringLiteral("error")).toString(
                obj.value(QStringLiteral("message")).toString(QStringLiteral("cyime 命令失败")));
            return errorObject(obj.value(QStringLiteral("code")).toString(QStringLiteral("cli_error")), message, obj);
        }
        if (exitCode != 0) {
            const QString message = !errText.isEmpty()
                ? errText
                : obj.value(QStringLiteral("error")).toString(
                      obj.value(QStringLiteral("message")).toString(raw.isEmpty() ? QStringLiteral("cyime 命令失败") : raw));
            return errorObject(QStringLiteral("cli_error"), message, obj);
        }
        QJsonObject o;
        o.insert(QStringLiteral("ok"), true);
        o.insert(QStringLiteral("data"), obj);
        o.insert(QStringLiteral("raw"), raw);
        o.insert(QStringLiteral("exit_code"), exitCode);
        return o;
    }

    if (exitCode != 0) {
        return errorObject(QStringLiteral("cli_error"),
                           !errText.isEmpty() ? errText : (raw.isEmpty() ? QStringLiteral("cyime 退出码 %1").arg(exitCode) : raw),
                           value);
    }
    QJsonObject o;
    o.insert(QStringLiteral("ok"), true);
    o.insert(QStringLiteral("data"), value);
    o.insert(QStringLiteral("raw"), raw);
    o.insert(QStringLiteral("exit_code"), exitCode);
    return o;
}

QJsonObject DaemonClient::callCliJson(const QStringList &args, int timeoutMs)
{
    auto missing = [this]() {
        QJsonObject o;
        o.insert(QStringLiteral("ok"), false);
        o.insert(QStringLiteral("code"), QStringLiteral("cli_missing"));
        o.insert(QStringLiteral("message"), QStringLiteral("未找到命令行工具 %1（请安装 cyime，或设置 CYIME_BIN 指向可执行文件）").arg(cliProgram()));
        o.insert(QStringLiteral("exit_code"), -1);
        return o;
    };
    const QString executable = cliPath();
    if (executable.isEmpty()) {
        return missing();
    }
    QProcess proc;
    QEventLoop loop;
    QTimer timer;
    timer.setSingleShot(true);
    bool started = false;
    bool finished = false;
    bool failedStart = false;
    QObject::connect(&proc, &QProcess::started, &loop, [&]() {
        started = true;
        loop.quit();
    });
    QObject::connect(&proc, QOverload<QProcess::ProcessError>::of(&QProcess::errorOccurred), &loop,
                     [&](QProcess::ProcessError e) {
                         if (e == QProcess::FailedToStart) {
                             failedStart = true;
                             loop.quit();
                         }
                     });
    QObject::connect(&proc, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), &loop,
                     [&](int, QProcess::ExitStatus) {
                         finished = true;
                         loop.quit();
                     });
    QObject::connect(&timer, &QTimer::timeout, &loop, [&]() { loop.quit(); });

    timer.start(2000);
    proc.start(executable, QStringList{QStringLiteral("--json")} + args);
    if (!started && !finished && !failedStart) {
        loop.exec(QEventLoop::ExcludeUserInputEvents);
    }
    if (failedStart) {
        return missing();
    }
    if (!started && !finished) {
        if (proc.state() != QProcess::NotRunning) {
            proc.kill();
            proc.waitForFinished(500);
        }
        return missing();
    }
    if (!finished) {
        timer.start(qMax(0, timeoutMs));
        loop.exec(QEventLoop::ExcludeUserInputEvents);
    }
    if (!finished) {
        proc.kill();
        proc.waitForFinished(1000);
        QJsonObject o;
        o.insert(QStringLiteral("ok"), false);
        o.insert(QStringLiteral("code"), QStringLiteral("cli_timeout"));
        o.insert(QStringLiteral("message"), QStringLiteral("cyime 命令执行超时：%1").arg(args.join(QLatin1Char(' '))));
        o.insert(QStringLiteral("exit_code"), -1);
        return o;
    }
    return parseCliOutput(proc.exitCode(), proc.readAllStandardOutput(), proc.readAllStandardError());
}

QVariantMap DaemonClient::callCli(const QVariantList &args, int timeoutMs)
{
    return callCliJson(variantToStringList(args), timeoutMs).toVariantMap();
}

void DaemonClient::runCliAsync(const QString &requestId, const QVariantList &args, int timeoutMs)
{
    const QStringList argList = variantToStringList(args);
    auto *proc = new QProcess(this);
    if (m_pendingCli.contains(requestId)) {
        QProcess *old = m_pendingCli.take(requestId);
        if (old) {
            old->disconnect(this);
            if (old->state() != QProcess::NotRunning) {
                old->kill();
            }
            old->deleteLater();
        }
    }
    m_pendingCli.insert(requestId, proc);

    auto reported = std::make_shared<bool>(false);
    auto timedOut = std::make_shared<bool>(false);

    auto finish = [this, proc, requestId, argList, reported](int exitCode, QProcess::ExitStatus status, bool wasTimeout) {
        if (*reported || m_pendingCli.value(requestId) != proc) {
            return;
        }
        *reported = true;
        const QByteArray out = proc->readAllStandardOutput();
        const QByteArray err = proc->readAllStandardError();
        QJsonObject result;
        if (wasTimeout) {
            result.insert(QStringLiteral("ok"), false);
            result.insert(QStringLiteral("code"), QStringLiteral("cli_timeout"));
            result.insert(QStringLiteral("message"), QStringLiteral("cyime 命令执行超时：%1").arg(argList.join(QLatin1Char(' '))));
            result.insert(QStringLiteral("raw"), QString::fromUtf8(out) + QString::fromUtf8(err));
            result.insert(QStringLiteral("exit_code"), exitCode);
        } else if (status == QProcess::CrashExit) {
            result.insert(QStringLiteral("ok"), false);
            result.insert(QStringLiteral("code"), QStringLiteral("cli_crash"));
            result.insert(QStringLiteral("message"), QStringLiteral("cyime 命令异常退出：%1").arg(argList.join(QLatin1Char(' '))));
            result.insert(QStringLiteral("raw"), QString::fromUtf8(out) + QString::fromUtf8(err));
            result.insert(QStringLiteral("exit_code"), exitCode);
        } else {
            result = parseCliOutput(exitCode, out, err);
        }
        QString output = QString::fromUtf8(out).trimmed();
        const QString errText = QString::fromUtf8(err).trimmed();
        if (!errText.isEmpty()) {
            output += (output.isEmpty() ? QString() : QStringLiteral("\n")) + errText;
        }
        emit cliFinished(requestId, exitCode, output, result.toVariantMap());
    };

    connect(proc, &QProcess::finished, this, [finish, timedOut](int exitCode, QProcess::ExitStatus status) {
        finish(exitCode, status, *timedOut);
    });
    connect(proc, &QProcess::errorOccurred, this, [this, proc, requestId, reported](QProcess::ProcessError e) {
        if (e != QProcess::FailedToStart) {
            return;
        }
        if (*reported || m_pendingCli.value(requestId) != proc) {
            return;
        }
        *reported = true;
        m_pendingCli.remove(requestId);
        QJsonObject result;
        result.insert(QStringLiteral("ok"), false);
        result.insert(QStringLiteral("code"), QStringLiteral("cli_missing"));
        result.insert(QStringLiteral("message"), QStringLiteral("未找到命令行工具 %1（请安装 cyime，或设置 CYIME_BIN 指向可执行文件）").arg(cliProgram()));
        result.insert(QStringLiteral("raw"), QString());
        result.insert(QStringLiteral("exit_code"), -1);
        emit cliFinished(requestId, -1, result.value(QStringLiteral("message")).toString(), result.toVariantMap());
        proc->deleteLater();
    });
    connect(proc, &QProcess::finished, this, [this, proc, requestId]() {
        if (m_pendingCli.value(requestId) == proc) {
            m_pendingCli.remove(requestId);
        }
        proc->deleteLater();
    });

    QTimer *timer = new QTimer(proc);
    timer->setSingleShot(true);
    connect(timer, &QTimer::timeout, this, [proc, timedOut]() {
        if (proc->state() != QProcess::NotRunning) {
            *timedOut = true;
            proc->kill();
        }
    });
    if (timeoutMs > 0) {
        timer->start(timeoutMs);
    }

    const QString executable = cliPath();
    if (executable.isEmpty()) {
        // Trigger the same notification as a failed start without launching anything.
        QMetaObject::invokeMethod(proc, [this, proc, requestId, reported, finish]() {
            if (*reported || m_pendingCli.value(requestId) != proc) {
                return;
            }
            *reported = true;
            m_pendingCli.remove(requestId);
            QJsonObject result;
            result.insert(QStringLiteral("ok"), false);
            result.insert(QStringLiteral("code"), QStringLiteral("cli_missing"));
            result.insert(QStringLiteral("message"), QStringLiteral("未找到命令行工具 %1（请安装 cyime，或设置 CYIME_BIN 指向可执行文件）").arg(cliProgram()));
            result.insert(QStringLiteral("raw"), QString());
            result.insert(QStringLiteral("exit_code"), -1);
            emit cliFinished(requestId, -1, result.value(QStringLiteral("message")).toString(), result.toVariantMap());
            proc->deleteLater();
        }, Qt::QueuedConnection);
        return;
    }
    proc->start(executable, QStringList{QStringLiteral("--json")} + argList);
}

QVariantMap DaemonClient::paths() const
{
    return cyimePathsToMap(cyimeResolvePaths());
}
