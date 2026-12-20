#ifndef CYIME_ADDON_CYIME_IPC_HPP
#define CYIME_ADDON_CYIME_IPC_HPP

#include <json-c/json.h>

#include <atomic>
#include <cstdint>
#include <memory>
#include <string>

namespace cyime::ipc {

/// Resolved the same way as cyime_protocol::paths::XdgPaths::control_socket():
/// CYIME_HOME wins; otherwise XDG_RUNTIME_DIR; otherwise $HOME/.local/state/run.
/// The socket path is <runtime_dir>/cyime/control.sock.
std::string controlSocketPath();

struct ControlReply {
    bool ok = false;
    bool transportError = false;
    std::string errCode;
    std::string errMessage;
    std::shared_ptr<json_object> payload;

    std::string payloadType() const;
    std::string payloadString(const char *key, const std::string &def = std::string()) const;
    bool payloadBool(const char *key, bool def = false) const;
    uint64_t payloadU64(const char *key, uint64_t def = 0) const;
};

class ControlClient {
public:
    ControlClient();
    ~ControlClient();
    ControlClient(const ControlClient &) = delete;
    ControlClient &operator=(const ControlClient &) = delete;

    void close();
    bool connected() const { return fd_ >= 0; }

    /// Reuse the existing connection or perform connect + Hello/Welcome handshake.
    bool ensureConnected(int timeoutMs = 300, const std::atomic<bool> *cancel = nullptr);

    ControlReply request(const std::string &json, int timeoutMs = 500,
                         const std::atomic<bool> *cancel = nullptr);
    ControlReply getConfig(int timeoutMs = 400, const std::atomic<bool> *cancel = nullptr);
    ControlReply dictationStart(const std::string &mode, const std::string &language, int timeoutMs = 800,
                                const std::atomic<bool> *cancel = nullptr);
    ControlReply dictationChunk(uint64_t sessionId, const std::string &pcmS16leBase64, int timeoutMs = 1500,
                                const std::atomic<bool> *cancel = nullptr);
    ControlReply dictationPoll(uint64_t sessionId, int timeoutMs = 250,
                               const std::atomic<bool> *cancel = nullptr);
    ControlReply dictationStop(uint64_t sessionId, int timeoutMs = 500, const std::atomic<bool> *cancel = nullptr);
    ControlReply dictationCancel(uint64_t sessionId, int timeoutMs = 300,
                                 const std::atomic<bool> *cancel = nullptr);

private:
    bool connectAndHandshake(int timeoutMs, const std::atomic<bool> *cancel = nullptr);
    bool sendFrame(const std::string &json, int timeoutMs, const std::atomic<bool> *cancel = nullptr);
    bool readFrame(std::string &out, int timeoutMs, const std::atomic<bool> *cancel = nullptr);

    int fd_ = -1;
    int64_t lastConnectAttemptMs_ = 0;
};

} // namespace cyime::ipc

#endif
