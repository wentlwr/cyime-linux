#include "cyime_ipc.hpp"

#include <json-c/json.h>

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <thread>
#include <unistd.h>
#include <vector>

namespace {

int gFailures = 0;

void check(bool cond, const char *what) {
    if (cond) {
        std::printf("ok   %s\n", what);
    } else {
        std::fprintf(stderr, "FAIL %s\n", what);
        ++gFailures;
    }
}

bool readExact(int fd, char *buf, size_t n) {
    size_t got = 0;
    while (got < n) {
        const ssize_t r = ::recv(fd, buf + got, n - got, 0);
        if (r <= 0) {
            return false;
        }
        got += static_cast<size_t>(r);
    }
    return true;
}

bool readFrame(int fd, std::string &out) {
    unsigned char hdr[4];
    if (!readExact(fd, reinterpret_cast<char *>(hdr), 4)) {
        return false;
    }
    const uint32_t len = (static_cast<uint32_t>(hdr[0]) << 24) | (static_cast<uint32_t>(hdr[1]) << 16) |
                         (static_cast<uint32_t>(hdr[2]) << 8) | static_cast<uint32_t>(hdr[3]);
    if (len > 8u * 1024u * 1024u) {
        return false;
    }
    out.resize(len);
    return len == 0 || readExact(fd, out.data(), len);
}

bool writeFrame(int fd, const std::string &json) {
    const uint32_t len = static_cast<uint32_t>(json.size());
    unsigned char hdr[4] = {
        static_cast<unsigned char>((len >> 24) & 0xff),
        static_cast<unsigned char>((len >> 16) & 0xff),
        static_cast<unsigned char>((len >> 8) & 0xff),
        static_cast<unsigned char>(len & 0xff),
    };
    std::string frame(reinterpret_cast<const char *>(hdr), 4);
    frame += json;
    size_t off = 0;
    while (off < frame.size()) {
        const ssize_t n = ::send(fd, frame.data() + off, frame.size() - off, MSG_NOSIGNAL);
        if (n <= 0) {
            return false;
        }
        off += static_cast<size_t>(n);
    }
    return true;
}

std::string field(json_object *obj, const char *key) {
    json_object *v = nullptr;
    if (obj && json_object_object_get_ex(obj, key, &v) && v && json_object_get_type(v) == json_type_string) {
        return json_object_get_string(v);
    }
    return std::string();
}

} // namespace

int main() {
    char tmpl[] = "/tmp/cyime-ipc-smoke-XXXXXX";
    const char *dir = ::mkdtemp(tmpl);
    check(dir != nullptr, "mkdtemp");
    if (!dir) {
        return 1;
    }
    ::setenv("CYIME_HOME", dir, 1);
    ::setenv("XDG_STATE_HOME", (std::string(dir) + "/state").c_str(), 1);
    ::unsetenv("XDG_RUNTIME_DIR");
    std::string sockDir = std::string(dir) + "/run/cyime";
    ::mkdir((std::string(dir) + "/run").c_str(), 0700);
    ::mkdir(sockDir.c_str(), 0700);
    const std::string sockPath = cyime::ipc::controlSocketPath();
    check(sockPath == sockDir + "/control.sock", "socket path resolution under CYIME_HOME");

    const int listenFd = ::socket(AF_UNIX, SOCK_STREAM, 0);
    check(listenFd >= 0, "listen socket");
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    std::strncpy(addr.sun_path, sockPath.c_str(), sizeof(addr.sun_path) - 1);
    check(::bind(listenFd, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) == 0, "bind unix socket");
    check(::listen(listenFd, 4) == 0, "listen unix socket");

    std::mutex reqMutex;
    std::vector<std::string> requests;
    std::thread server([&]() {
        const int fd = ::accept(listenFd, nullptr, nullptr);
        if (fd < 0) {
            return;
        }
        std::string msg;
        if (readFrame(fd, msg)) {
            {
                std::lock_guard<std::mutex> lock(reqMutex);
                requests.push_back(msg);
            }
            writeFrame(fd, R"({"protocol_version":4,"server_version":"mock","accepted":true,"message":null,"capabilities":[]})");
        }
        int pollCount = 0;
        while (readFrame(fd, msg)) {
            json_object *root = json_tokener_parse(msg.c_str());
            const std::string type = field(root, "type");
            if (root) {
                json_object_put(root);
            }
            {
                std::lock_guard<std::mutex> lock(reqMutex);
                requests.push_back(msg);
            }
            if (type == "get_config") {
                writeFrame(fd, R"({"type":"ok","payload":{"type":"config","schema":"rime_ice","keymap":{"voice_trigger":"ctrl+alt+v","voice_trigger_mode":"hold"}}})");
            } else if (type == "dictation_start") {
                writeFrame(fd, R"({"type":"ok","payload":{"type":"dictation_started","session_id":7,"sample_rate":16000,"channels":1}})");
            } else if (type == "dictation_poll") {
                if (pollCount++ == 0) {
                    writeFrame(fd, R"({"type":"ok","payload":{"type":"dictation_events","events":[{"type":"partial","session_id":7,"text":"ni"},{"type":"final","session_id":7,"text":"你好","mode":"dictation","duration_ms":12,"latency_ms":3,"engine":"mock"}]}})");
                } else {
                    writeFrame(fd, R"({"type":"ok","payload":{"type":"dictation_events","events":[]}})");
                }
            } else if (type == "dictation_stop" || type == "dictation_cancel") {
                writeFrame(fd, R"({"type":"ok","payload":{"type":"ack"}})");
            } else {
                writeFrame(fd, R"({"type":"err","code":"unsupported","message":"nope"})");
            }
        }
        ::close(fd);
    });

    cyime::ipc::ControlClient client;
    check(client.ensureConnected(1500), "handshake succeeds");
    auto cfg = client.getConfig(1500);
    check(cfg.ok, "get_config ok");
    check(cfg.payloadType() == "config", "config payload type");
    check(cfg.payloadString("schema") == "rime_ice", "config schema parsed");
    check(cfg.payload != nullptr, "config payload retained after parse");

    auto start = client.dictationStart("dictation", "zh", 1500);
    check(start.ok, "dictation_start ok");
    check(start.payloadType() == "dictation_started", "dictation_started payload type");
    check(start.payloadU64("session_id", 0) == 7, "session id parsed");

    auto poll = client.dictationPoll(7, 1500);
    check(poll.ok && poll.payloadType() == "dictation_events", "dictation_poll payload type");
    bool sawPartial = false;
    bool sawFinal = false;
    std::string finalText;
    json_object *events = nullptr;
    if (poll.payload && json_object_object_get_ex(poll.payload.get(), "events", &events) && events) {
        const size_t n = json_object_array_length(events);
        for (size_t i = 0; i < n; ++i) {
            json_object *item = json_object_array_get_idx(events, i);
            const std::string t = field(item, "type");
            if (t == "partial") {
                sawPartial = true;
            } else if (t == "final") {
                sawFinal = true;
                finalText = field(item, "text");
            }
        }
    }
    check(sawPartial && sawFinal, "dictation events parsed");
    check(finalText == "你好", "final text");

    auto stop = client.dictationStop(7, 1500);
    check(stop.ok && stop.payloadType() == "ack", "dictation_stop ack");
    auto cancel = client.dictationCancel(7, 1500);
    check(cancel.ok && cancel.payloadType() == "ack", "dictation_cancel ack");

    auto err = client.request(R"({"type":"shutdown"})", 1500);
    check(!err.ok && !err.transportError && err.errCode == "unsupported", "err response parsed");

    client.close();
    ::shutdown(listenFd, SHUT_RDWR);
    ::close(listenFd);
    server.join();

    {
        std::lock_guard<std::mutex> lock(reqMutex);
        bool helloOk = false;
        bool startModeOk = false;
        bool sawGetConfig = false;
        for (const auto &r : requests) {
            if (r.find("\"protocol_version\":4") != std::string::npos &&
                r.find("\"component\":\"fcitx5-cyime\"") != std::string::npos) {
                helloOk = true;
            }
            if (r.find("\"type\":\"dictation_start\"") != std::string::npos &&
                r.find("\"mode\":\"dictation\"") != std::string::npos &&
                r.find("\"language\":\"zh\"") != std::string::npos) {
                startModeOk = true;
            }
            if (r.find("\"type\":\"get_config\"") != std::string::npos) {
                sawGetConfig = true;
            }
        }
        check(helloOk, "hello frame fields");
        check(sawGetConfig, "get_config request sent");
        check(startModeOk, "dictation_start request fields");
    }

    ::unlink(sockPath.c_str());
    std::string cmd = std::string("rm -rf '") + dir + "'";
    (void)::system(cmd.c_str());

    if (gFailures == 0) {
        std::printf("ipc_smoke: PASS\n");
        return 0;
    }
    std::printf("ipc_smoke: %d failure(s)\n", gFailures);
    return 1;
}
