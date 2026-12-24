#include "cyime_ipc.hpp"

#include <algorithm>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <string>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include <fcntl.h>
#include <poll.h>

namespace cyime::ipc {

namespace {

constexpr uint32_t kMaxFrameBytes = 32u * 1024u * 1024u;
constexpr uint32_t kProtocolVersion = 5;
constexpr const char *kClientVersion = "1.16.13";
constexpr int64_t kConnectBackoffMs = 2000;

int64_t nowMs() {
    timespec ts{};
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return static_cast<int64_t>(ts.tv_sec) * 1000 + ts.tv_nsec / 1000000;
}

std::string envPath(const char *key) {
    const char *v = std::getenv(key);
    if (!v || !*v) {
        return std::string();
    }
    return std::string(v);
}

bool cancelled(const std::atomic<bool> *cancel) {
    return cancel && cancel->load();
}

int waitFd(int fd, short events, int timeoutMs, const std::atomic<bool> *cancel = nullptr) {
    if (timeoutMs < 0) {
        timeoutMs = 0;
    }
    const int64_t deadline = nowMs() + timeoutMs;
    pollfd pfd{};
    pfd.fd = fd;
    pfd.events = events;
    for (;;) {
        if (cancelled(cancel)) {
            errno = EINTR;
            return -1;
        }
        int waitMs = timeoutMs;
        if (cancel) {
            const int64_t remaining = deadline - nowMs();
            if (remaining <= 0) {
                return 0;
            }
            waitMs = static_cast<int>(std::min<int64_t>(100, remaining));
        }
        int r = 0;
        do {
            r = poll(&pfd, 1, waitMs);
        } while (r < 0 && errno == EINTR && !cancelled(cancel));
        if (r != 0 || !cancel || nowMs() >= deadline) {
            return r;
        }
    }
}

bool setNonBlocking(int fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0) {
        return false;
    }
    return fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0;
}

std::string fieldString(json_object *obj, const char *key) {
    json_object *v = nullptr;
    if (obj && json_object_is_type(obj, json_type_object) && json_object_object_get_ex(obj, key, &v) &&
        v && json_object_is_type(v, json_type_string)) {
        return json_object_get_string(v);
    }
    return std::string();
}

} // namespace

std::string controlSocketPath() {
    std::string runtimeDir;
    if (auto home = envPath("CYIME_HOME"); !home.empty()) {
        runtimeDir = home + "/run";
    } else {
        runtimeDir = envPath("XDG_RUNTIME_DIR");
        if (runtimeDir.empty()) {
            std::string stateHome = envPath("XDG_STATE_HOME");
            if (stateHome.empty()) {
                std::string home2 = envPath("HOME");
                if (home2.empty()) {
                    return std::string();
                }
                stateHome = home2 + "/.local/state";
            }
            runtimeDir = stateHome + "/run";
        }
    }
    return runtimeDir + "/cyime/control.sock";
}

std::string ControlReply::payloadType() const {
    if (!payload) {
        return std::string();
    }
    return fieldString(payload.get(), "type");
}

std::string ControlReply::payloadString(const char *key, const std::string &def) const {
    if (!payload) {
        return def;
    }
    std::string s = fieldString(payload.get(), key);
    return s.empty() ? def : s;
}

bool ControlReply::payloadBool(const char *key, bool def) const {
    json_object *v = nullptr;
    if (payload && json_object_object_get_ex(payload.get(), key, &v) && v &&
        json_object_is_type(v, json_type_boolean)) {
        return json_object_get_boolean(v) != 0;
    }
    return def;
}

uint64_t ControlReply::payloadU64(const char *key, uint64_t def) const {
    json_object *v = nullptr;
    if (payload && json_object_object_get_ex(payload.get(), key, &v) && v &&
        json_object_is_type(v, json_type_int)) {
        int64_t n = json_object_get_int64(v);
        return n < 0 ? def : static_cast<uint64_t>(n);
    }
    return def;
}

ControlClient::ControlClient() = default;

ControlClient::~ControlClient() { close(); }

void ControlClient::close() {
    if (fd_ >= 0) {
        ::close(fd_);
        fd_ = -1;
        lastConnectAttemptMs_ = 0;
    }
}

bool ControlClient::sendFrame(const std::string &json, int timeoutMs, const std::atomic<bool> *cancel) {
    if (fd_ < 0 || json.size() > kMaxFrameBytes || cancelled(cancel)) {
        return false;
    }
    uint32_t len = static_cast<uint32_t>(json.size());
    unsigned char header[4] = {
        static_cast<unsigned char>((len >> 24) & 0xff),
        static_cast<unsigned char>((len >> 16) & 0xff),
        static_cast<unsigned char>((len >> 8) & 0xff),
        static_cast<unsigned char>(len & 0xff),
    };
    std::string frame;
    frame.reserve(4 + json.size());
    frame.append(reinterpret_cast<const char *>(header), 4);
    frame.append(json);

    size_t offset = 0;
    int64_t deadline = nowMs() + timeoutMs;
    while (offset < frame.size()) {
        if (cancelled(cancel)) {
            return false;
        }
        ssize_t n = ::send(fd_, frame.data() + offset, frame.size() - offset, MSG_NOSIGNAL);
        if (n > 0) {
            offset += static_cast<size_t>(n);
            continue;
        }
        if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR)) {
            int remaining = static_cast<int>(deadline - nowMs());
            if (remaining <= 0 || waitFd(fd_, POLLOUT, remaining, cancel) <= 0) {
                return false;
            }
            continue;
        }
        return false;
    }
    return true;
}

bool ControlClient::readFrame(std::string &out, int timeoutMs, const std::atomic<bool> *cancel) {
    if (fd_ < 0 || cancelled(cancel)) {
        return false;
    }
    int64_t deadline = nowMs() + timeoutMs;
    auto readExact = [&](char *buf, size_t want) -> bool {
        size_t got = 0;
        while (got < want) {
            if (cancelled(cancel)) {
                return false;
            }
            ssize_t n = ::recv(fd_, buf + got, want - got, 0);
            if (n > 0) {
                got += static_cast<size_t>(n);
                continue;
            }
            if (n == 0) {
                return false;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
                int remaining = static_cast<int>(deadline - nowMs());
                if (remaining <= 0 || waitFd(fd_, POLLIN, remaining, cancel) <= 0) {
                    return false;
                }
                continue;
            }
            return false;
        }
        return true;
    };

    unsigned char header[4];
    if (!readExact(reinterpret_cast<char *>(header), 4)) {
        return false;
    }
    uint32_t len = (static_cast<uint32_t>(header[0]) << 24) |
                   (static_cast<uint32_t>(header[1]) << 16) |
                   (static_cast<uint32_t>(header[2]) << 8) |
                   static_cast<uint32_t>(header[3]);
    if (len > kMaxFrameBytes) {
        return false;
    }
    out.resize(len);
    if (len > 0 && !readExact(out.data(), len)) {
        return false;
    }
    return true;
}

bool ControlClient::connectAndHandshake(int timeoutMs, const std::atomic<bool> *cancel) {
    close();
    if (cancelled(cancel)) {
        return false;
    }
    std::string path = controlSocketPath();
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    if (path.size() + 1 > sizeof(addr.sun_path)) {
        return false;
    }
    std::memcpy(addr.sun_path, path.c_str(), path.size() + 1);

    int fd = ::socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) {
        return false;
    }
    if (!setNonBlocking(fd)) {
        ::close(fd);
        return false;
    }
    int r = ::connect(fd, reinterpret_cast<sockaddr *>(&addr), sizeof(addr));
    if (r < 0 && errno != EINPROGRESS) {
        ::close(fd);
        return false;
    }
    if (r < 0) {
        if (waitFd(fd, POLLOUT, timeoutMs, cancel) <= 0) {
            ::close(fd);
            return false;
        }
        int soError = 0;
        socklen_t soLen = sizeof(soError);
        if (::getsockopt(fd, SOL_SOCKET, SO_ERROR, &soError, &soLen) < 0 || soError != 0) {
            ::close(fd);
            return false;
        }
    }
    fd_ = fd;

    std::string hello = "{\"protocol_version\":" + std::to_string(kProtocolVersion) +
                        ",\"component\":\"fcitx5-cyime\",\"version\":\"" + kClientVersion +
                        "\",\"capabilities\":[],\"pid\":" + std::to_string(::getpid()) + "}";
    if (!sendFrame(hello, timeoutMs, cancel)) {
        close();
        return false;
    }
    std::string welcome;
    if (!readFrame(welcome, timeoutMs, cancel)) {
        close();
        return false;
    }
    json_object *root = json_tokener_parse(welcome.c_str());
    if (!root || !json_object_is_type(root, json_type_object)) {
        if (root) {
            json_object_put(root);
        }
        close();
        return false;
    }
    bool accepted = false;
    json_object *acc = nullptr;
    if (json_object_object_get_ex(root, "accepted", &acc) && acc &&
        json_object_is_type(acc, json_type_boolean)) {
        accepted = json_object_get_boolean(acc) != 0;
    }
    json_object *ver = nullptr;
    uint32_t peerVersion = 0;
    if (json_object_object_get_ex(root, "protocol_version", &ver) && ver &&
        json_object_is_type(ver, json_type_int)) {
        peerVersion = static_cast<uint32_t>(json_object_get_int(ver));
    }
    json_object_put(root);
    if (!accepted || peerVersion != kProtocolVersion) {
        close();
        return false;
    }
    return true;
}

bool ControlClient::ensureConnected(int timeoutMs, const std::atomic<bool> *cancel) {
    if (fd_ >= 0) {
        return true;
    }
    if (cancelled(cancel)) {
        return false;
    }
    int64_t now = nowMs();
    if (lastConnectAttemptMs_ != 0 && now - lastConnectAttemptMs_ < kConnectBackoffMs) {
        return false;
    }
    const int64_t previousAttempt = lastConnectAttemptMs_;
    lastConnectAttemptMs_ = now;
    if (connectAndHandshake(timeoutMs, cancel) && fd_ >= 0) {
        return true;
    }
    if (cancelled(cancel)) {
        lastConnectAttemptMs_ = previousAttempt;
    }
    fd_ = -1;
    return false;
}

ControlReply ControlClient::request(const std::string &json, int timeoutMs, const std::atomic<bool> *cancel) {
    ControlReply reply;
    if (cancelled(cancel)) {
        reply.transportError = true;
        reply.errCode = "cancelled";
        reply.errMessage = "control request cancelled";
        return reply;
    }
    if (!ensureConnected(std::min(timeoutMs, 300), cancel)) {
        reply.transportError = true;
        reply.errCode = cancelled(cancel) ? "cancelled" : "";
        reply.errMessage = cancelled(cancel) ? "control request cancelled" : "cyime daemon is not reachable";
        return reply;
    }
    if (!sendFrame(json, timeoutMs, cancel)) {
        close();
        reply.transportError = true;
        reply.errCode = cancelled(cancel) ? "cancelled" : "";
        reply.errMessage = cancelled(cancel) ? "control request cancelled" : "failed to send control request";
        return reply;
    }
    std::string text;
    if (!readFrame(text, timeoutMs, cancel)) {
        close();
        reply.transportError = true;
        reply.errCode = cancelled(cancel) ? "cancelled" : "";
        reply.errMessage = cancelled(cancel) ? "control request cancelled" : "failed to read control response";
        return reply;
    }
    json_object *root = json_tokener_parse(text.c_str());
    if (!root || !json_object_is_type(root, json_type_object)) {
        if (root) {
            json_object_put(root);
        }
        reply.errMessage = "invalid control response json";
        return reply;
    }
    std::string type = fieldString(root, "type");
    if (type == "ok") {
        json_object *payload = nullptr;
        if (json_object_object_get_ex(root, "payload", &payload) && payload) {
            json_object_get(payload);
            reply.payload = std::shared_ptr<json_object>(payload, [](json_object *o) {
                if (o) {
                    json_object_put(o);
                }
            });
            reply.ok = true;
        } else {
            reply.errMessage = "control response missing payload";
        }
    } else if (type == "err") {
        reply.errCode = fieldString(root, "code");
        reply.errMessage = fieldString(root, "message");
    } else {
        reply.errMessage = "unexpected control response type";
    }
    json_object_put(root);
    return reply;
}

ControlReply ControlClient::getConfig(int timeoutMs, const std::atomic<bool> *cancel) {
    return request("{\"type\":\"get_config\"}", timeoutMs, cancel);
}

ControlReply ControlClient::dictationStart(const std::string &mode, const std::string &language,
                                           int timeoutMs, const std::atomic<bool> *cancel) {
    json_object *root = json_object_new_object();
    if (!root) {
        ControlReply reply;
        reply.errMessage = "out of memory";
        return reply;
    }
    json_object_object_add(root, "type", json_object_new_string("dictation_start"));
    json_object_object_add(root, "mode", json_object_new_string(mode.c_str()));
    json_object_object_add(root, "language", json_object_new_string(language.c_str()));
    const std::string body = json_object_to_json_string_ext(root, JSON_C_TO_STRING_PLAIN);
    json_object_put(root);
    return request(body, timeoutMs, cancel);
}

ControlReply ControlClient::dictationChunk(uint64_t sessionId, const std::string &pcmS16leBase64,
                                           int timeoutMs, const std::atomic<bool> *cancel) {
    return request("{\"type\":\"dictation_chunk\",\"session_id\":" + std::to_string(sessionId) +
                       ",\"pcm_s16le_b64\":\"" + pcmS16leBase64 + "\"}",
                   timeoutMs, cancel);
}

ControlReply ControlClient::dictationPoll(uint64_t sessionId, int timeoutMs,
                                          const std::atomic<bool> *cancel) {
    return request("{\"type\":\"dictation_poll\",\"session_id\":" + std::to_string(sessionId) + "}",
                   timeoutMs, cancel);
}

ControlReply ControlClient::dictationStop(uint64_t sessionId, int timeoutMs, const std::atomic<bool> *cancel) {
    return request("{\"type\":\"dictation_stop\",\"session_id\":" + std::to_string(sessionId) + "}",
                   timeoutMs, cancel);
}

ControlReply ControlClient::dictationCancel(uint64_t sessionId, int timeoutMs,
                                            const std::atomic<bool> *cancel) {
    return request("{\"type\":\"dictation_cancel\",\"session_id\":" + std::to_string(sessionId) + "}",
                   timeoutMs, cancel);
}

} // namespace cyime::ipc
