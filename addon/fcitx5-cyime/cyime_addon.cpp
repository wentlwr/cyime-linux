#include "cyime_engine.hpp"
#include "cyime_ipc.hpp"

#include <fcitx-utils/event.h>
#include <fcitx-utils/eventloopinterface.h>
#include <fcitx-utils/key.h>
#include <fcitx-utils/keysym.h>
#include <fcitx-utils/log.h>
#include <fcitx/addonfactory.h>
#include <fcitx/addoninstance.h>
#include <fcitx/addonmanager.h>
#include <fcitx/candidatelist.h>
#include <fcitx/event.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextmanager.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/userinterface.h>
#include <fcitx/surroundingtext.h>
#include <fcitx-utils/utf8.h>

#include <json-c/json.h>

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <condition_variable>
#include <csignal>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <poll.h>
#include <spawn.h>
#include <string>
#include <sys/types.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>
#include <utility>
#include <vector>

extern char **environ;

FCITX_DEFINE_LOG_CATEGORY(cyimeAddonLog, "addon.cyime")

FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, showDictation, void(bool, const std::string &));
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, setDictationError, void(const std::string &));
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, hideSymbolPanel, void());

namespace {

constexpr int kHoldThresholdMs = 850;
constexpr int kDictationStartTimeoutMs = 30000; // cold speech model load can take several seconds
constexpr size_t kMicChunkBytes = 3200; // 100 ms of 16 kHz mono s16le PCM

struct MicProcess {
    pid_t pid = -1;
    int fd = -1;
};

std::string base64Encode(const uint8_t *data, size_t len) {
    static const char kTable[] =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    std::string out;
    out.reserve(((len + 2) / 3) * 4);
    size_t i = 0;
    while (i + 3 <= len) {
        const uint32_t v = (static_cast<uint32_t>(data[i]) << 16) |
                           (static_cast<uint32_t>(data[i + 1]) << 8) |
                           static_cast<uint32_t>(data[i + 2]);
        out.push_back(kTable[(v >> 18) & 63]);
        out.push_back(kTable[(v >> 12) & 63]);
        out.push_back(kTable[(v >> 6) & 63]);
        out.push_back(kTable[v & 63]);
        i += 3;
    }
    if (i < len) {
        const size_t rem = len - i;
        uint32_t v = static_cast<uint32_t>(data[i]) << 16;
        if (rem == 2) {
            v |= static_cast<uint32_t>(data[i + 1]) << 8;
        }
        out.push_back(kTable[(v >> 18) & 63]);
        out.push_back(kTable[(v >> 12) & 63]);
        out.push_back(rem == 2 ? kTable[(v >> 6) & 63] : '=');
        out.push_back('=');
    }
    return out;
}

bool hasToneDigit(const std::string &code) {
    for (char c : code) {
        if (c == '7' || c == '8' || c == '9' || c == '0') {
            return true;
        }
    }
    return false;
}

bool spawnMicCommand(const char *exe, const std::vector<std::string> &args, MicProcess &out) {
    int pipeFds[2];
    if (pipe2(pipeFds, O_CLOEXEC) != 0) {
        return false;
    }
    const int devNull = open("/dev/null", O_RDWR | O_CLOEXEC);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, pipeFds[1], STDOUT_FILENO);
    if (devNull >= 0) {
        posix_spawn_file_actions_adddup2(&actions, devNull, STDIN_FILENO);
        posix_spawn_file_actions_adddup2(&actions, devNull, STDERR_FILENO);
    }
    std::vector<char *> argv;
    argv.reserve(args.size() + 2);
    argv.push_back(const_cast<char *>(exe));
    for (const auto &arg : args) {
        argv.push_back(const_cast<char *>(arg.c_str()));
    }
    argv.push_back(nullptr);
    pid_t pid = -1;
    const int rc = posix_spawnp(&pid, exe, &actions, nullptr, argv.data(), environ);
    posix_spawn_file_actions_destroy(&actions);
    if (devNull >= 0) {
        close(devNull);
    }
    close(pipeFds[1]);
    if (rc != 0) {
        close(pipeFds[0]);
        return false;
    }
    const int flags = fcntl(pipeFds[0], F_GETFL, 0);
    if (flags >= 0) {
        fcntl(pipeFds[0], F_SETFL, flags | O_NONBLOCK);
    }
    out.pid = pid;
    out.fd = pipeFds[0];
    return true;
}

bool startMicrophone(MicProcess &mic, std::string &command) {
    struct Candidate {
        const char *exe;
        std::vector<std::string> args;
        const char *label;
    };
    const std::vector<Candidate> candidates = {
        {"pw-record", {"--raw", "--format", "s16", "--rate", "16000", "--channels", "1", "-"}, "pw-record"},
        {"parec", {"--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=100"}, "parec"},
        {"arecord", {"-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"}, "arecord"},
    };
    for (const auto &candidate : candidates) {
        if (spawnMicCommand(candidate.exe, candidate.args, mic)) {
            command = candidate.label;
            return true;
        }
    }
    return false;
}

void stopMicrophone(MicProcess &mic) {
    if (mic.fd >= 0) {
        close(mic.fd);
        mic.fd = -1;
    }
    if (mic.pid > 0) {
        kill(mic.pid, SIGTERM);
        int status = 0;
        bool reaped = false;
        const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(500);
        for (;;) {
            const pid_t r = waitpid(mic.pid, &status, WNOHANG);
            if (r == mic.pid) {
                reaped = true;
                break;
            }
            if (r < 0 && errno != EINTR) {
                reaped = true;
                break;
            }
            if (std::chrono::steady_clock::now() >= deadline) {
                break;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        if (!reaped) {
            kill(mic.pid, SIGKILL);
            while (waitpid(mic.pid, &status, 0) < 0 && errno == EINTR) {
            }
        }
        mic.pid = -1;
    }
}

std::string lowerAscii(std::string s) {
    for (char &c : s) {
        if (c >= 'A' && c <= 'Z') {
            c = static_cast<char>(c - 'A' + 'a');
        }
    }
    return s;
}

void appendUtf8(std::string &out, uint32_t cp) {
    if (cp <= 0x7f) {
        out.push_back(static_cast<char>(cp));
    } else if (cp <= 0x7ff) {
        out.push_back(static_cast<char>(0xc0 | (cp >> 6)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3f)));
    } else if (cp <= 0xffff) {
        out.push_back(static_cast<char>(0xe0 | (cp >> 12)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3f)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3f)));
    } else if (cp <= 0x10ffff) {
        out.push_back(static_cast<char>(0xf0 | (cp >> 18)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3f)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3f)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3f)));
    }
}

uint32_t decodeSingleUtf8(const std::string &s) {
    if (s.empty()) {
        return 0;
    }
    const auto *p = reinterpret_cast<const unsigned char *>(s.data());
    const size_t n = s.size();
    uint32_t cp = 0;
    size_t len = 0;
    if (p[0] < 0x80) {
        cp = p[0];
        len = 1;
    } else if ((p[0] & 0xe0) == 0xc0) {
        cp = p[0] & 0x1f;
        len = 2;
    } else if ((p[0] & 0xf0) == 0xe0) {
        cp = p[0] & 0x0f;
        len = 3;
    } else if ((p[0] & 0xf8) == 0xf0) {
        cp = p[0] & 0x07;
        len = 4;
    } else {
        return 0;
    }
    if (n < len) {
        return 0;
    }
    for (size_t i = 1; i < len; ++i) {
        if ((p[i] & 0xc0) != 0x80) {
            return 0;
        }
        cp = (cp << 6) | (p[i] & 0x3f);
    }
    if (len == 1 && n != 1) {
        return 0;
    }
    return cp;
}

size_t utf8ByteOffsetForChar(const std::string &s, int charIndex) {
    if (charIndex <= 0) {
        return 0;
    }
    size_t i = 0;
    int count = 0;
    while (i < s.size() && count < charIndex) {
        const auto c = static_cast<unsigned char>(s[i]);
        size_t len = 1;
        if ((c & 0x80) == 0) {
            len = 1;
        } else if ((c & 0xe0) == 0xc0) {
            len = 2;
        } else if ((c & 0xf0) == 0xe0) {
            len = 3;
        } else if ((c & 0xf8) == 0xf0) {
            len = 4;
        }
        if (len > s.size() - i) {
            len = s.size() - i;
        }
        i += len;
        ++count;
    }
    return i;
}

fcitx::KeyStates modifierStatesForSym(fcitx::KeySym sym) {
    switch (sym) {
    case FcitxKey_Shift_L:
    case FcitxKey_Shift_R:
        return fcitx::KeyStates(fcitx::KeyState::Shift);
    case FcitxKey_Control_L:
    case FcitxKey_Control_R:
        return fcitx::KeyStates(fcitx::KeyState::Ctrl);
    case FcitxKey_Alt_L:
    case FcitxKey_Alt_R:
        return fcitx::KeyStates(fcitx::KeyState::Alt);
    case FcitxKey_Super_L:
    case FcitxKey_Super_R:
    case FcitxKey_Meta_L:
    case FcitxKey_Meta_R:
        return fcitx::KeyStates(fcitx::KeyState::Super);
    case FcitxKey_Caps_Lock:
        return fcitx::KeyStates(fcitx::KeyState::CapsLock);
    default:
        return fcitx::KeyStates(fcitx::KeyState::NoState);
    }
}

bool isModifierKeySym(fcitx::KeySym sym) {
    switch (sym) {
    case FcitxKey_Shift_L:
    case FcitxKey_Shift_R:
    case FcitxKey_Control_L:
    case FcitxKey_Control_R:
    case FcitxKey_Alt_L:
    case FcitxKey_Alt_R:
    case FcitxKey_Super_L:
    case FcitxKey_Super_R:
    case FcitxKey_Meta_L:
    case FcitxKey_Meta_R:
    case FcitxKey_Caps_Lock:
    case FcitxKey_ISO_Level3_Shift:
        return true;
    default:
        return false;
    }
}

int64_t keyEventId(const fcitx::Key &key) {
    if (key.code() > 0) {
        return static_cast<int64_t>(key.code());
    }
    // Some frontends omit hardware codes and change the symbol on Shift release.
    const auto sym = key.sym();
    if (sym >= FcitxKey_A && sym <= FcitxKey_Z) {
        return -(static_cast<int64_t>(sym) + FcitxKey_a - FcitxKey_A);
    }
    return -static_cast<int64_t>(sym);
}

fcitx::KeyStates heldModifierStates() {
    return fcitx::KeyStates(fcitx::KeyState::Shift) |
           fcitx::KeyStates(fcitx::KeyState::Ctrl) |
           fcitx::KeyStates(fcitx::KeyState::Alt) |
           fcitx::KeyStates(fcitx::KeyState::Super);
}

bool isTriggerComboModifier(fcitx::KeySym sym, fcitx::KeyStates triggerMods) {
    const auto state = modifierStatesForSym(sym) & heldModifierStates();
    if (state == fcitx::KeyState::NoState) {
        return false;
    }
    return (triggerMods & state) != fcitx::KeyState::NoState;
}

uint32_t shiftedAscii(uint32_t cp) {
    if (cp >= 'a' && cp <= 'z') {
        return cp - 'a' + 'A';
    }
    if (cp >= 'A' && cp <= 'Z') {
        return cp;
    }
    switch (cp) {
    case '1': return '!';
    case '2': return '@';
    case '3': return '#';
    case '4': return '$';
    case '5': return '%';
    case '6': return '^';
    case '7': return '&';
    case '8': return '*';
    case '9': return '(';
    case '0': return ')';
    case '-': return '_';
    case '=': return '+';
    case '[': return '{';
    case ']': return '}';
    case '\\': return '|';
    case ';': return ':';
    case '\'': return '"';
    case '`': return '~';
    case ',': return '<';
    case '.': return '>';
    case '/': return '?';
    default: return cp;
    }
}

const char *namedKeyForSym(fcitx::KeySym sym) {
    switch (sym) {
    case FcitxKey_Return: return "Return";
    case FcitxKey_KP_Enter: return "KP_Enter";
    case FcitxKey_ISO_Enter: return "Return";
    case FcitxKey_BackSpace: return "BackSpace";
    case FcitxKey_Escape: return "Escape";
    case FcitxKey_Tab: return "Tab";
    case FcitxKey_Delete: return "Delete";
    case FcitxKey_Insert: return "Insert";
    case FcitxKey_Home: return "Home";
    case FcitxKey_End: return "End";
    case FcitxKey_Prior: return "Page_Up";
    case FcitxKey_Next: return "Page_Down";
    case FcitxKey_Left: return "Left";
    case FcitxKey_Right: return "Right";
    case FcitxKey_Up: return "Up";
    case FcitxKey_Down: return "Down";
    case FcitxKey_F1: return "F1";
    case FcitxKey_F2: return "F2";
    case FcitxKey_F3: return "F3";
    case FcitxKey_F4: return "F4";
    case FcitxKey_F5: return "F5";
    case FcitxKey_F6: return "F6";
    case FcitxKey_F7: return "F7";
    case FcitxKey_F8: return "F8";
    case FcitxKey_F9: return "F9";
    case FcitxKey_F10: return "F10";
    case FcitxKey_F11: return "F11";
    case FcitxKey_F12: return "F12";
    case FcitxKey_space: return "space";
    case FcitxKey_minus: return "minus";
    case FcitxKey_plus: return "plus";
    case FcitxKey_equal: return "equal";
    case FcitxKey_bracketleft: return "bracketleft";
    case FcitxKey_bracketright: return "bracketright";
    case FcitxKey_semicolon: return "semicolon";
    case FcitxKey_apostrophe: return "apostrophe";
    case FcitxKey_grave: return "grave";
    case FcitxKey_comma: return "comma";
    case FcitxKey_period: return "period";
    case FcitxKey_slash: return "slash";
    case FcitxKey_backslash: return "backslash";
    case FcitxKey_KP_0: return "KP_0";
    case FcitxKey_KP_1: return "KP_1";
    case FcitxKey_KP_2: return "KP_2";
    case FcitxKey_KP_3: return "KP_3";
    case FcitxKey_KP_4: return "KP_4";
    case FcitxKey_KP_5: return "KP_5";
    case FcitxKey_KP_6: return "KP_6";
    case FcitxKey_KP_7: return "KP_7";
    case FcitxKey_KP_8: return "KP_8";
    case FcitxKey_KP_9: return "KP_9";
    case FcitxKey_KP_Add: return "KP_Add";
    case FcitxKey_KP_Subtract: return "KP_Subtract";
    case FcitxKey_KP_Decimal: return "KP_Decimal";
    case FcitxKey_Multi_key: return "Multi_key";
    case FcitxKey_Alt_L: return "Alt_L";
    case FcitxKey_Alt_R: return "Alt_R";
    case FcitxKey_Control_L: return "Control_L";
    case FcitxKey_Control_R: return "Control_R";
    case FcitxKey_Shift_L: return "Shift_L";
    case FcitxKey_Shift_R: return "Shift_R";
    case FcitxKey_Super_L: return "Super_L";
    case FcitxKey_Super_R: return "Super_R";
    case FcitxKey_Meta_L: return "Meta_L";
    case FcitxKey_Meta_R: return "Meta_R";
    case FcitxKey_Caps_Lock: return "Caps_Lock";
    case FcitxKey_Pause: return "Pause";
    case FcitxKey_Scroll_Lock: return "Scroll_Lock";
    case FcitxKey_Num_Lock: return "Num_Lock";
    case FcitxKey_Menu: return "Menu";
    case FcitxKey_Print: return "Print";
    default: return nullptr;
    }
}

std::vector<std::string> modifiersForEvent(const fcitx::KeyEvent &event) {
    std::vector<std::string> mods;
    const auto states = event.rawKey().states();
    if (states.test(fcitx::KeyState::Shift)) {
        mods.emplace_back("shift");
    }
    if (states.test(fcitx::KeyState::Ctrl)) {
        mods.emplace_back("ctrl");
    }
    if (states.test(fcitx::KeyState::Alt)) {
        mods.emplace_back("alt");
    }
    if (states.test(fcitx::KeyState::Super)) {
        mods.emplace_back("super");
    }
    if (states.test(fcitx::KeyState::CapsLock)) {
        mods.emplace_back("lock");
    }
    return mods;
}

bool buildKeyInput(const fcitx::KeyEvent &event, cyime::KeyInput &out) {
    const fcitx::KeySym sym = event.key().sym();
    if (sym == FcitxKey_None) {
        return false;
    }
    out.mods = modifiersForEvent(event);
    bool mainRowPlus = sym == FcitxKey_plus;
    if (sym == FcitxKey_equal &&
        std::find(out.mods.begin(), out.mods.end(), std::string("shift")) != out.mods.end()) {
        mainRowPlus = true;
    }
    if (mainRowPlus) {
        out.mods.erase(std::remove(out.mods.begin(), out.mods.end(), std::string("shift")),
                       out.mods.end());
    }
    out.release = event.isRelease();
    out.repeat = false;
    if (mainRowPlus) {
        out.code = "plus";
        return true;
    }
    if (const char *named = namedKeyForSym(sym)) {
        out.code = named;
        return true;
    }
    uint32_t cp = fcitx::Key::keySymToUnicode(sym);
    if (cp == 0 || cp < 0x20 || cp == 0x7f) {
        return false;
    }
    out.code.clear();
    appendUtf8(out.code, cp);
    return true;
}

bool parseKeySpec(const std::string &spec, fcitx::KeySym &outSym, fcitx::KeyStates &outMods) {
    std::vector<std::string> parts;
    size_t start = 0;
    while (start <= spec.size()) {
        const size_t pos = spec.find('+', start);
        std::string part = pos == std::string::npos ? spec.substr(start) : spec.substr(start, pos - start);
        const size_t b = part.find_first_not_of(" \t");
        const size_t e = part.find_last_not_of(" \t");
        if (b != std::string::npos) {
            parts.push_back(part.substr(b, e - b + 1));
        }
        if (pos == std::string::npos) {
            break;
        }
        start = pos + 1;
    }
    if (parts.empty()) {
        return false;
    }
    fcitx::KeyStates mods{fcitx::KeyState::NoState};
    for (size_t i = 0; i + 1 < parts.size(); ++i) {
        const std::string lower = lowerAscii(parts[i]);
        if (lower == "shift") {
            mods |= fcitx::KeyStates(fcitx::KeyState::Shift);
        } else if (lower == "ctrl" || lower == "control") {
            mods |= fcitx::KeyStates(fcitx::KeyState::Ctrl);
        } else if (lower == "alt" || lower == "mod1") {
            mods |= fcitx::KeyStates(fcitx::KeyState::Alt);
        } else if (lower == "super" || lower == "meta" || lower == "mod4" || lower == "win" || lower == "cmd") {
            mods |= fcitx::KeyStates(fcitx::KeyState::Super);
        } else if (lower == "lock" || lower == "capslock" || lower == "caps_lock") {
            mods |= fcitx::KeyStates(fcitx::KeyState::CapsLock);
        } else {
            return false;
        }
    }
    const std::string &token = parts.back();
    std::string keyToken = token;
    if (lowerAscii(token) == "plus") {
        keyToken = "+";
    }
    const uint32_t cp = decodeSingleUtf8(keyToken);
    if (cp != 0 && cp < 0x80 && mods.test(fcitx::KeyState::Shift)) {
        const uint32_t shifted = shiftedAscii(cp);
        if (shifted != cp) {
            keyToken = std::string(1, static_cast<char>(shifted));
        }
    }
    fcitx::Key key(keyToken.c_str());
    if (key.sym() == FcitxKey_None) {
        return false;
    }
    outSym = key.sym();
    outMods = mods;
    return true;
}

bool protocolToFcitxKey(const std::string &code, const std::vector<std::string> &mods, fcitx::Key &outKey) {
    if (code.empty()) {
        return false;
    }
    fcitx::KeyStates states{fcitx::KeyState::NoState};
    for (const auto &m : mods) {
        if (m == "shift") {
            states |= fcitx::KeyStates(fcitx::KeyState::Shift);
        } else if (m == "ctrl" || m == "control") {
            states |= fcitx::KeyStates(fcitx::KeyState::Ctrl);
        } else if (m == "alt") {
            states |= fcitx::KeyStates(fcitx::KeyState::Alt);
        } else if (m == "super" || m == "meta") {
            states |= fcitx::KeyStates(fcitx::KeyState::Super);
        } else if (m == "lock" || m == "capslock") {
            states |= fcitx::KeyStates(fcitx::KeyState::CapsLock);
        }
    }
    std::string token = code == "plus" ? std::string("+") : code;
    uint32_t cp = decodeSingleUtf8(code);
    if (cp != 0) {
        if (cp >= 'A' && cp <= 'Z') {
            cp = cp - 'A' + 'a';
        }
        token.clear();
        appendUtf8(token, cp);
    }
    fcitx::Key key(token.c_str());
    if (key.sym() == FcitxKey_None) {
        return false;
    }
    outKey = fcitx::Key(key.sym(), states);
    return true;
}

std::string uuidToHex(const fcitx::ICUUID &uuid) {
    static const char kHex[] = "0123456789abcdef";
    std::string out;
    out.reserve(uuid.size() * 2);
    for (auto b : uuid) {
        out.push_back(kHex[(b >> 4) & 0xf]);
        out.push_back(kHex[b & 0xf]);
    }
    return out;
}

int hexVal(char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return c - 'a' + 10;
    }
    if (c >= 'A' && c <= 'F') {
        return c - 'A' + 10;
    }
    return -1;
}

bool hexToUuid(const std::string &hex, fcitx::ICUUID &out) {
    if (hex.size() != out.size() * 2) {
        return false;
    }
    for (size_t i = 0; i < out.size(); ++i) {
        const int hi = hexVal(hex[2 * i]);
        const int lo = hexVal(hex[2 * i + 1]);
        if (hi < 0 || lo < 0) {
            return false;
        }
        out[i] = static_cast<uint8_t>((hi << 4) | lo);
    }
    return true;
}

std::string jsonStringField(json_object *obj, const char *key) {
    json_object *v = nullptr;
    if (!obj || !json_object_object_get_ex(obj, key, &v) || !v || json_object_get_type(v) != json_type_string) {
        return std::string();
    }
    const char *s = json_object_get_string(v);
    return s ? std::string(s) : std::string();
}

uint64_t jsonU64Field(json_object *obj, const char *key) {
    json_object *v = nullptr;
    if (!obj || !json_object_object_get_ex(obj, key, &v) || !v || json_object_get_type(v) != json_type_int) {
        return 0;
    }
    return static_cast<uint64_t>(json_object_get_int64(v));
}

class CyimeCandidateWord final : public fcitx::CandidateWord {
public:
    CyimeCandidateWord(const std::string &text, const std::optional<std::string> &label,
                       const std::optional<std::string> &comment, bool placeHolder, std::function<void(fcitx::InputContext *)> onSelect)
        : onSelect_(std::move(onSelect)) {
        setText(fcitx::Text(text));
        if (comment && !comment->empty()) {
            setComment(fcitx::Text(*comment));
        }
        if (label && !label->empty()) {
            setCustomLabel(fcitx::Text(*label));
        }
        if (placeHolder) {
            setPlaceHolder(true);
        }
    }

    void select(fcitx::InputContext *ic) const override {
        if (onSelect_) {
            onSelect_(ic);
        }
    }

private:
    std::function<void(fcitx::InputContext *)> onSelect_;
};

} // namespace

class CyimeIme final : public fcitx::InputMethodEngineV2 {
public:
    explicit CyimeIme(fcitx::Instance *instance);
    ~CyimeIme() override;

    std::vector<fcitx::InputMethodEntry> listInputMethods() override;
    void keyEvent(const fcitx::InputMethodEntry &entry, fcitx::KeyEvent &event) override;
    void activate(const fcitx::InputMethodEntry &entry, fcitx::InputContextEvent &event) override;
    void deactivate(const fcitx::InputMethodEntry &entry, fcitx::InputContextEvent &event) override;
    void reset(const fcitx::InputMethodEntry &entry, fcitx::InputContextEvent &event) override;

    void selectCandidateGlobal(fcitx::InputContext *ic, int index);

private:
    struct IcState {
        std::unique_ptr<cyime::Engine> engine;
        cyime::Snapshot snapshot;
        bool hasPanel = false;
        // Remember the actual insertion site, even when identical words occur twice.
        std::optional<unsigned int> commitStart;
        std::string committed;
        bool shiftTapPending = false;
        bool backspaceHoldConsumed = false;
        fcitx::KeySym shiftTapSym = FcitxKey_None;
    };

    struct DictationEvent {
        enum Kind { Started = 1, Partial = 2, Final = 3, Failed = 4 };
        uint64_t epoch = 0;
        Kind kind = Failed;
        uint64_t sessionId = 0;
        std::string text;
    };

    struct WorkerCtx {
        uint64_t epoch = 0;
        std::string icUuid;
        std::atomic<bool> cancel{false};
        std::atomic<bool> stop{false};
        std::atomic<bool> finished{false};
        std::thread thread;
    };

    void ensureConfig();
    void startConfigPolling();
    void applyPendingConfig();
    void scheduleConfigTimer();
    void applyConfigJson(json_object *payload);
    void applyTriggerSpec(const std::string &spec);
    IcState *ensureState(fcitx::InputContext *ic);
    IcState *findState(fcitx::InputContext *ic);
    void pruneStates();
    void updatePanel(fcitx::InputContext *ic, IcState &st, const cyime::Snapshot &snap);
    void clearPanel(fcitx::InputContext *ic, IcState &st);
    bool applyReply(fcitx::InputContext *ic, IcState &st, const cyime::Reply &reply, fcitx::KeyEvent *event,
                    const cyime::KeyInput *sourceKey);
    void showInfo(fcitx::InputContext *ic, const std::string &text);
    bool showDictationUi(bool visible, const std::string &partial);
    bool setDictationErrorUi(const std::string &error);
    void hideDictationUi();
    void scheduleDictationUiHide(int delayMs);

    void installShiftTapWatchers();
    void handleShiftTapKey(fcitx::KeyEvent &event);
    void applyShiftTap(fcitx::InputContext *ic, IcState &st, fcitx::KeySym sym);
    void clearShiftTap(fcitx::InputContext *ic);

    bool matchesTrigger(const fcitx::KeyEvent &event) const;
    void handleTriggerPress(fcitx::InputContext *ic, int64_t keyId);
    void handleTriggerRelease();
    void scheduleHoldTimer(int delayMs);
    void cancelHoldTimer();
    void onHoldThreshold();
    bool hasOtherKeysHeld() const;

    void startDictation(const std::string &icUuid);
    void requestStopDictation();
    void cancelDictation();
    void spawnWorker(uint64_t epoch, const std::string &icUuid);
    void dictationWorkerLoop(uint64_t epoch, WorkerCtx *ctx);
    void postDictationEvent(DictationEvent ev);
    void wakeLoop();
    void drainWorkerEvents();
    void processDictationEvent(const DictationEvent &ev);
    void reapWorkers();
    fcitx::InputContext *findInputContextByUuid(const std::string &uuidHex) const;

    fcitx::Instance *instance_;

    std::map<std::string, IcState> states_;

    bool configLoaded_ = false;
    bool hasConfigJson_ = false;
    bool showComment_ = true;
    std::string configJson_;
    std::thread configPollThread_;
    std::mutex configPollMutex_;
    std::condition_variable configPollCv_;
    std::string pendingConfigPayload_;
    bool hasPendingConfigPayload_ = false;
    std::atomic<bool> configPollStop_{false};

    std::string schema_ = "rime_ice";

    bool triggerValid_ = false;
    std::string triggerSpec_;
    fcitx::KeySym triggerSym_ = FcitxKey_None;
    fcitx::KeyStates triggerMods_{fcitx::KeyState::NoState};
    std::string triggerMode_ = "hold";
    int64_t triggerDownId_ = 0;

    bool holdActive_ = false;
    bool holdThresholdFired_ = false;
    std::string holdIcUuid_;
    std::map<int64_t, fcitx::KeySym> pressedKeys_;
    int64_t holdTriggerKeyId_ = 0;

    bool dictationActive_ = false;
    bool dictationStopRequested_ = false;
    uint64_t dictationEpoch_ = 0;
    uint64_t dictationSession_ = 0;
    std::string dictationTargetUuid_;

    std::mutex eventMutex_;
    std::vector<DictationEvent> pendingEvents_;
    std::vector<std::shared_ptr<WorkerCtx>> workers_;
    std::unique_ptr<fcitx::EventSourceAsync> wakeSource_;
    fcitx::EventSourceAsync *wakeSourcePtr_ = nullptr;

    std::unique_ptr<fcitx::EventSourceTime> holdTimer_;
    std::unique_ptr<fcitx::EventSourceTime> configTimer_;
    std::unique_ptr<fcitx::EventSourceTime> dictationUiTimer_;
    std::vector<std::unique_ptr<fcitx::EventSourceTime>> staleTimers_;

    bool keyDownSeen_ = false;
    fcitx::Key lastDownKey_{};
    int lastDownTime_ = 0;

    std::unique_ptr<fcitx::HandlerTableEntry<fcitx::EventHandler>> shiftTapKeyWatcher_;
    std::unique_ptr<fcitx::HandlerTableEntry<fcitx::EventHandler>> shiftTapFocusWatcher_;
    std::unique_ptr<fcitx::HandlerTableEntry<fcitx::EventHandler>> shiftTapSwitchWatcher_;
    std::thread dictPreloadThread_;
};

CyimeIme::CyimeIme(fcitx::Instance *instance) : instance_(instance) {
    dictPreloadThread_ = std::thread([] { cyime::Engine::preload(); });
    wakeSource_ = instance_->eventLoop().addAsyncEvent([this](fcitx::EventSource *) {
        drainWorkerEvents();
        return true;
    });
    wakeSourcePtr_ = wakeSource_.get();
    installShiftTapWatchers();
    scheduleConfigTimer();
    ensureConfig();
}

CyimeIme::~CyimeIme() {
    configPollStop_.store(true);
    configPollCv_.notify_all();
    if (configPollThread_.joinable()) {
        configPollThread_.join();
    }
    if (dictPreloadThread_.joinable()) {
        dictPreloadThread_.join();
    }
    shiftTapKeyWatcher_.reset();
    shiftTapFocusWatcher_.reset();
    shiftTapSwitchWatcher_.reset();
    holdTimer_.reset();
    configTimer_.reset();
    dictationUiTimer_.reset();
    staleTimers_.clear();
    std::vector<std::shared_ptr<WorkerCtx>> workers;
    workers.swap(workers_);
    for (auto &ctx : workers) {
        ctx->cancel.store(true);
        ctx->stop.store(true);
    }
    for (auto &ctx : workers) {
        if (ctx->thread.joinable()) {
            ctx->thread.join();
        }
    }
    wakeSourcePtr_ = nullptr;
    wakeSource_.reset();
    states_.clear();
}

void CyimeIme::installShiftTapWatchers() {
    shiftTapKeyWatcher_ = instance_->watchEvent(
        fcitx::EventType::InputContextKeyEvent, fcitx::EventWatcherPhase::PreInputMethod,
        [this](fcitx::Event &event) { handleShiftTapKey(static_cast<fcitx::KeyEvent &>(event)); });
    shiftTapFocusWatcher_ = instance_->watchEvent(
        fcitx::EventType::InputContextFocusOut, fcitx::EventWatcherPhase::Default,
        [this](fcitx::Event &event) {
            clearShiftTap(static_cast<fcitx::FocusOutEvent &>(event).inputContext());
        });
    shiftTapSwitchWatcher_ = instance_->watchEvent(
        fcitx::EventType::InputContextSwitchInputMethod, fcitx::EventWatcherPhase::Default,
        [this](fcitx::Event &event) {
            clearShiftTap(
                static_cast<fcitx::InputContextSwitchInputMethodEvent &>(event).inputContext());
        });
}

void CyimeIme::clearShiftTap(fcitx::InputContext *ic) {
    if (IcState *st = findState(ic)) {
        st->shiftTapPending = false;
        st->shiftTapSym = FcitxKey_None;
    }
}

void CyimeIme::handleShiftTapKey(fcitx::KeyEvent &event) {
    fcitx::InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    if (instance_->inputMethod(ic) != "cyime") {
        clearShiftTap(ic);
        return;
    }
    const fcitx::KeySym sym = event.rawKey().sym();
    IcState *st = findState(ic);
    if (sym != FcitxKey_Shift_L && sym != FcitxKey_Shift_R) {
        if (!event.isRelease() && st) {
            st->shiftTapPending = false;
            st->shiftTapSym = FcitxKey_None;
        }
        return;
    }
    if (triggerValid_ && triggerSym_ == sym) {
        clearShiftTap(ic);
        return;
    }
    if (event.isRelease()) {
        if (st && st->shiftTapPending && st->shiftTapSym == sym) {
            st->shiftTapPending = false;
            st->shiftTapSym = FcitxKey_None;
            event.filter();
            applyShiftTap(ic, *st, sym);
        }
        return;
    }
    const auto states = event.rawKey().states();
    const bool hasCommandModifier = states.test(fcitx::KeyState::Ctrl) ||
                                    states.test(fcitx::KeyState::Alt) ||
                                    states.test(fcitx::KeyState::Super);
    if (hasCommandModifier) {
        clearShiftTap(ic);
        return;
    }
    if (st && st->shiftTapPending) {
        clearShiftTap(ic);
        event.filter();
        return;
    }
    st = ensureState(ic);
    if (!st || !st->engine || !st->engine->valid()) {
        return;
    }
    if (states.test(fcitx::KeyState::Repeat)) {
        event.filter();
        return;
    }
    st->shiftTapPending = true;
    st->shiftTapSym = sym;
    event.filter();
}

void CyimeIme::applyShiftTap(fcitx::InputContext *ic, IcState &st, fcitx::KeySym sym) {
    if (!st.engine || !st.engine->valid()) {
        return;
    }
    cyime::KeyInput ki;
    ki.code = sym == FcitxKey_Shift_R ? "Shift_R" : "Shift_L";
    ki.release = false;
    ki.repeat = false;
    cyime::Reply reply = st.engine->key(ki);
    FCITX_INFO() << "cyime: shift tap toggled ascii_mode=" << (reply.snapshot.ascii_mode ? 1 : 0);
    applyReply(ic, st, reply, nullptr, &ki);
}

std::vector<fcitx::InputMethodEntry> CyimeIme::listInputMethods() {
    std::vector<fcitx::InputMethodEntry> result;
    fcitx::InputMethodEntry entry("cyime", "CyIME", "zh_CN", "cyime");
    entry.setNativeName("CyIME");
    entry.setIcon("cyime");
    entry.setLabel("中");
    entry.setConfigurable(false);
    result.push_back(std::move(entry));
    return result;
}

fcitx::InputContext *CyimeIme::findInputContextByUuid(const std::string &uuidHex) const {
    fcitx::ICUUID uuid{};
    if (!hexToUuid(uuidHex, uuid)) {
        return nullptr;
    }
    return instance_->inputContextManager().findByUUID(uuid);
}

void CyimeIme::pruneStates() {
    for (auto it = states_.begin(); it != states_.end();) {
        fcitx::ICUUID uuid{};
        if (!hexToUuid(it->first, uuid) || !instance_->inputContextManager().findByUUID(uuid)) {
            it = states_.erase(it);
        } else {
            ++it;
        }
    }
}

CyimeIme::IcState *CyimeIme::findState(fcitx::InputContext *ic) {
    if (!ic) {
        return nullptr;
    }
    auto it = states_.find(uuidToHex(ic->uuid()));
    if (it == states_.end()) {
        return nullptr;
    }
    return &it->second;
}

CyimeIme::IcState *CyimeIme::ensureState(fcitx::InputContext *ic) {
    std::string key = uuidToHex(ic->uuid());
    auto it = states_.find(key);
    if (it != states_.end()) {
        return &it->second;
    }
    IcState st;
    const char *cfg = hasConfigJson_ ? configJson_.c_str() : nullptr;
    const char *schema = !schema_.empty() ? schema_.c_str() : "rime_ice";
    st.engine = cyime::Engine::create(cfg, schema);
    if (!st.engine || !st.engine->valid()) {
        st.engine = cyime::Engine::create(cfg, nullptr);
    }
    if (!st.engine || !st.engine->valid()) {
        st.engine = cyime::Engine::create(nullptr, nullptr);
    }
    if (!st.engine || !st.engine->valid()) {
        FCITX_ERROR() << "cyime: failed to create engine";
    }
    auto res = states_.emplace(std::move(key), std::move(st));
    return &res.first->second;
}

void CyimeIme::ensureConfig() {
    startConfigPolling();
    applyPendingConfig();
}

void CyimeIme::startConfigPolling() {
    if (configPollThread_.joinable()) {
        return;
    }
    configPollStop_.store(false);
    configPollThread_ = std::thread([this] {
        cyime::ipc::ControlClient client;
        int64_t delayMs = 1000;
        std::string lastPayload;
        bool haveLast = false;
        while (!configPollStop_.load()) {
            auto reply = client.getConfig(300, &configPollStop_);
            if (reply.ok && reply.payload && reply.payloadType() == "config") {
                std::string payload =
                    json_object_to_json_string_ext(reply.payload.get(), JSON_C_TO_STRING_PLAIN);
                if (!payload.empty() && (!haveLast || payload != lastPayload)) {
                    lastPayload = payload;
                    haveLast = true;
                    {
                        std::lock_guard<std::mutex> lock(configPollMutex_);
                        pendingConfigPayload_ = std::move(payload);
                        hasPendingConfigPayload_ = true;
                    }
                    wakeLoop();
                }
                delayMs = 1000;
            } else {
                delayMs = std::min<int64_t>(delayMs * 2, 10000);
            }
            std::unique_lock<std::mutex> lock(configPollMutex_);
            configPollCv_.wait_for(lock, std::chrono::milliseconds(delayMs),
                                   [this] { return configPollStop_.load(); });
        }
    });
}

void CyimeIme::applyPendingConfig() {
    std::string payload;
    {
        std::lock_guard<std::mutex> lock(configPollMutex_);
        if (!hasPendingConfigPayload_) {
            return;
        }
        payload.swap(pendingConfigPayload_);
        hasPendingConfigPayload_ = false;
    }
    json_object *root = json_tokener_parse(payload.c_str());
    if (!root) {
        return;
    }
    applyConfigJson(root);
    json_object_put(root);
}

void CyimeIme::scheduleConfigTimer() {
    configTimer_ = instance_->eventLoop().addTimeEvent(
        CLOCK_MONOTONIC, fcitx::now(CLOCK_MONOTONIC) + 1000000ULL, 0,
        [this](fcitx::EventSourceTime *, uint64_t) {
            if (staleTimers_.size() > 8) {
                staleTimers_.erase(staleTimers_.begin(),
                                   staleTimers_.begin() + (staleTimers_.size() - 8));
            }
            staleTimers_.push_back(std::move(configTimer_));
            ensureConfig();
            scheduleConfigTimer();
            return false;
        });
}

void CyimeIme::applyTriggerSpec(const std::string &spec) {
    triggerSpec_ = spec;
    triggerValid_ = false;
    triggerSym_ = FcitxKey_None;
    triggerMods_ = fcitx::KeyStates(fcitx::KeyState::NoState);
    if (spec.empty()) {
        return;
    }
    fcitx::KeySym sym = FcitxKey_None;
    fcitx::KeyStates mods{fcitx::KeyState::NoState};
    if (!parseKeySpec(spec, sym, mods)) {
        FCITX_WARN() << "cyime: cannot parse voice_trigger key spec:" << spec;
        return;
    }
    const auto normalized = fcitx::Key(sym, mods).normalize();
    triggerSym_ = normalized.sym();
    triggerMods_ = normalized.states();
    triggerValid_ = true;
    FCITX_INFO() << "cyime: voice trigger" << spec << "mode" << triggerMode_;
}

void CyimeIme::applyConfigJson(json_object *payload) {
    if (!payload) {
        return;
    }
    json_object *copy = json_tokener_parse(
        json_object_to_json_string_ext(payload, JSON_C_TO_STRING_PLAIN));
    std::string newConfigJson;
    if (copy) {
        json_object_object_del(copy, "type");
        newConfigJson = json_object_to_json_string_ext(copy, JSON_C_TO_STRING_PLAIN);
        json_object_put(copy);
    }
    if (hasConfigJson_ && newConfigJson == configJson_) {
        return;
    }
    if (!newConfigJson.empty()) {
        configJson_ = newConfigJson;
        hasConfigJson_ = true;
    }

    std::string schema = "rime_ice";
    json_object *candidate = nullptr;
    json_object *show = nullptr;
    showComment_ = !json_object_object_get_ex(payload, "candidate", &candidate) ||
                   !json_object_object_get_ex(candidate, "show_comment", &show) ||
                   json_object_get_boolean(show);
    std::string triggerSpec;
    std::string triggerMode = "hold";
    json_object *schemaObj = nullptr;
    if (json_object_object_get_ex(payload, "schema", &schemaObj) && schemaObj &&
        json_object_get_type(schemaObj) == json_type_string) {
        const char *s = json_object_get_string(schemaObj);
        if (s && *s) {
            schema = s;
        }
    }
    json_object *keymap = nullptr;
    if (json_object_object_get_ex(payload, "keymap", &keymap) && keymap &&
        json_object_get_type(keymap) == json_type_object) {
        triggerSpec = jsonStringField(keymap, "voice_trigger");
        std::string mode = jsonStringField(keymap, "voice_trigger_mode");
        if (!mode.empty()) {
            triggerMode = mode;
        }
    }
    json_object *keys = nullptr;
    if (json_object_object_get_ex(payload, "keys", &keys) && keys &&
        json_object_get_type(keys) == json_type_object) {
        json_object *set = nullptr;
        if (json_object_object_get_ex(keys, "set", &set) && set &&
            json_object_get_type(set) == json_type_object) {
            json_object *entry = nullptr;
            if (json_object_object_get_ex(set, "voice_trigger", &entry) && entry &&
                json_object_get_type(entry) == json_type_array) {
                if (json_object_array_length(entry) == 0) {
                    triggerSpec.clear();
                } else {
                    json_object *first = json_object_array_get_idx(entry, 0);
                    if (first && json_object_get_type(first) == json_type_string) {
                        const char *s = json_object_get_string(first);
                        triggerSpec = s ? s : "";
                    }
                }
            }
            json_object *modeEntry = nullptr;
            if (json_object_object_get_ex(set, "voice_trigger_mode", &modeEntry) && modeEntry &&
                json_object_get_type(modeEntry) == json_type_array) {
                if (json_object_array_length(modeEntry) == 0) {
                    triggerMode = "hold";
                } else {
                    json_object *first = json_object_array_get_idx(modeEntry, 0);
                    const char *s = first && json_object_get_type(first) == json_type_string
                                         ? json_object_get_string(first)
                                         : nullptr;
                    triggerMode = s && std::string(s) == "toggle" ? "toggle" : "hold";
                }
            }
        }
        json_object *clear = nullptr;
        if (json_object_object_get_ex(keys, "clear", &clear) && clear &&
            json_object_get_type(clear) == json_type_array) {
            const size_t n = json_object_array_length(clear);
            for (size_t i = 0; i < n; ++i) {
                json_object *item = json_object_array_get_idx(clear, i);
                if (item && json_object_get_type(item) == json_type_string &&
                    std::string(json_object_get_string(item)) == "voice_trigger") {
                    triggerSpec.clear();
                }
            }
        }
    }
    schema_ = schema;
    json_object *speech = nullptr;
    json_object *enabled = nullptr;
    if (!json_object_object_get_ex(payload, "speech", &speech) ||
        !json_object_object_get_ex(speech, "enabled", &enabled) ||
        !json_object_is_type(enabled, json_type_boolean) || !json_object_get_boolean(enabled)) {
        triggerSpec.clear();
    }
    triggerMode = triggerMode == "toggle" ? "toggle" : "hold";
    if (triggerSpec != triggerSpec_ || triggerMode != triggerMode_) {
        cancelDictation();
    }
    triggerMode_ = triggerMode;
    applyTriggerSpec(triggerSpec);
    configLoaded_ = true;
    for (auto &kv : states_) {
        if (kv.second.engine && kv.second.engine->valid() && hasConfigJson_) {
            kv.second.engine->reloadConfig(configJson_);
        }
    }
}

void CyimeIme::showInfo(fcitx::InputContext *ic, const std::string &text) {
    if (!ic || text.empty()) {
        return;
    }
    instance_->showCustomInputMethodInformation(ic, text);
}

bool CyimeIme::showDictationUi(bool visible, const std::string &partial) {
    if (auto *ui = instance_->addonManager().addon("cyime-ui", false)) {
        ui->call<fcitx::ICyimeUI::showDictation>(visible, partial);
        return true;
    }
    fcitx::InputContext *ic = findInputContextByUuid(dictationTargetUuid_);
    if (!ic) {
        return false;
    }
    auto &panel = ic->inputPanel();
    if (!visible) {
        panel.setOverlayMessage(fcitx::Text());
    } else {
        panel.setOverlayMessage(fcitx::Text(partial.empty() ? "正在聆听…" : partial));
    }
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    return true;
}

bool CyimeIme::setDictationErrorUi(const std::string &error) {
    if (auto *ui = instance_->addonManager().addon("cyime-ui", false)) {
        ui->call<fcitx::ICyimeUI::setDictationError>(error);
        return true;
    }
    fcitx::InputContext *ic = findInputContextByUuid(dictationTargetUuid_);
    if (!ic) {
        return false;
    }
    auto &panel = ic->inputPanel();
    panel.setOverlayMessage(fcitx::Text(error));
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    return true;
}

void CyimeIme::hideDictationUi() {
    dictationUiTimer_.reset();
    showDictationUi(false, "");
}

void CyimeIme::scheduleDictationUiHide(int delayMs) {
    if (dictationUiTimer_) {
        staleTimers_.push_back(std::move(dictationUiTimer_));
    }
    dictationUiTimer_ = instance_->eventLoop().addTimeEvent(
        CLOCK_MONOTONIC, fcitx::now(CLOCK_MONOTONIC) + static_cast<uint64_t>(delayMs) * 1000ULL, 0,
        [this](fcitx::EventSourceTime *source, uint64_t) {
            if (dictationUiTimer_ && dictationUiTimer_.get() == source) {
                staleTimers_.push_back(std::move(dictationUiTimer_));
            }
            hideDictationUi();
            return false;
        });
}

void CyimeIme::updatePanel(fcitx::InputContext *ic, IcState &st, const cyime::Snapshot &snap) {
    auto &panel = ic->inputPanel();
    // 普通输入第一行只展示实际按下的按键；使用声调键时改显带声调符号的拼音，避免把 7/8/9/0 暴露在候选条上。
    const bool useTonePreedit = !snap.input_code.empty() && hasToneDigit(snap.input_code) && !snap.preedit.text.empty();
    const std::string displayPreedit = !snap.input_code.empty()
                                           ? (useTonePreedit ? snap.preedit.text : snap.input_code)
                                           : snap.preedit.text;
    const bool showPreedit = !displayPreedit.empty();
    const bool showCandidates = !snap.candidates.empty();

    std::string auxText;
    if (snap.aux.open && !snap.aux.label.empty()) {
        auxText = snap.aux.label;
    } else if (!showPreedit && !snap.status_messages.empty()) {
        auxText = snap.status_messages.front().text;
    }

    const bool anyVisible = showPreedit || showCandidates || !auxText.empty();
    if (!anyVisible) {
        if (st.hasPanel) {
            panel.reset();
            st.hasPanel = false;
            ic->updatePreedit();
            ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
        }
        return;
    }
    st.hasPanel = true;

    if (showPreedit) {
        const int byteOff = (useTonePreedit || snap.input_code.empty())
                                ? static_cast<int>(utf8ByteOffsetForChar(displayPreedit, snap.preedit.caret))
                                : static_cast<int>(displayPreedit.size());
        fcitx::Text preedit(displayPreedit);
        preedit.setCursor(byteOff);
        panel.setPreedit(snap.preedit.show_code_in_bar ? preedit : fcitx::Text());
        if (snap.preedit.style == "inline") {
            fcitx::Text clientPreedit(displayPreedit);
            clientPreedit.setCursor(byteOff);
            panel.setClientPreedit(clientPreedit);
        } else {
            panel.setClientPreedit(fcitx::Text());
        }
    } else {
        panel.setPreedit(fcitx::Text());
        panel.setClientPreedit(fcitx::Text());
    }

    if (!auxText.empty()) {
        panel.setAuxUp(fcitx::Text(auxText));
    } else {
        panel.setAuxUp(fcitx::Text());
    }
    panel.setAuxDown(fcitx::Text());

    if (showCandidates) {
        auto list = std::make_unique<fcitx::CommonCandidateList>();
        const int candidateCount = static_cast<int>(snap.candidates.size());
        int pageSize = snap.page.page_size > 0 ? snap.page.page_size : candidateCount;
        if (pageSize <= 0) {
            pageSize = 1;
        }
        list->setPageSize(pageSize);
        if (pageSize <= 9) {
            std::vector<std::string> labels;
            labels.reserve(static_cast<size_t>(pageSize));
            for (int i = 0; i < pageSize; ++i) {
                labels.push_back(std::to_string(i + 1));
            }
            list->setLabels(labels);
        }
        const int pageCount = candidateCount > 0 ? (candidateCount + pageSize - 1) / pageSize : 1;
        int page = snap.page.page;
        if (page < 0) {
            page = 0;
        }
        if (page >= pageCount) {
            page = pageCount - 1;
        }
        const int pageBase = page * pageSize;
        for (int i = 0; i < candidateCount; ++i) {
            const auto &cand = snap.candidates[static_cast<size_t>(i)];
            const int globalIndex = i;
            auto onSelect = [this, globalIndex](fcitx::InputContext *ctx) {
                if (ctx) {
                    this->selectCandidateGlobal(ctx, globalIndex);
                }
            };
            auto word = std::make_unique<CyimeCandidateWord>(cand.text, cand.label,
                                                              showComment_ ? cand.comment : std::nullopt,
                                                              !cand.selectable, std::move(onSelect));
            list->append(std::move(word));
        }
        list->setPage(page);
        int local = snap.highlight - pageBase;
        if (local < 0) {
            local = 0;
        }
        if (pageBase + local >= candidateCount) {
            local = candidateCount - pageBase - 1;
        }
        if (local >= 0) {
            list->setCursorIndex(local);
        }
        panel.setCandidateList(std::move(list));
    } else {
        panel.setCandidateList(nullptr);
    }

    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
}

void CyimeIme::clearPanel(fcitx::InputContext *ic, IcState &st) {
    if (!ic) {
        return;
    }
    auto &panel = ic->inputPanel();
    panel.reset();
    st.hasPanel = false;
    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
}

bool CyimeIme::applyReply(fcitx::InputContext *ic, IcState &st, const cyime::Reply &reply, fcitx::KeyEvent *event,
                          const cyime::KeyInput *sourceKey) {
    (void)sourceKey;
    if (!reply.ok) {
        return false;
    }
    const cyime::Snapshot &snap = reply.snapshot;
    const bool composingBefore = st.snapshot.composing || st.snapshot.editing;
    bool replacing = false;
    // Validate the entire edit before performing either effect. A stale or
    // unavailable surrounding-text cache cannot authorize a replacement.
    for (const auto &eff : reply.effects) {
        if (eff.type != cyime::Effect::Type::DeleteSurrounding) {
            continue;
        }
        const auto &around = ic->surroundingText();
        const bool matches = st.commitStart && ic->hasFocus() &&
            ic->capabilityFlags().test(fcitx::CapabilityFlag::SurroundingText) &&
            around.isValid() && around.cursor() == around.anchor() &&
            eff.after == 0 && eff.before > 0 &&
            static_cast<size_t>(eff.before) == fcitx::utf8::length(st.committed) &&
            around.cursor() == *st.commitStart + static_cast<unsigned int>(eff.before) &&
            around.text().compare(utf8ByteOffsetForChar(around.text(), *st.commitStart),
                                  st.committed.size(), st.committed) == 0;
        if (!matches) {
            st.snapshot = st.engine->deactivate().snapshot;
            st.commitStart.reset();
            st.committed.clear();
            clearPanel(ic, st);
            if (event) {
                event->filterAndAccept();
            }
            return true;
        }
        replacing = true;
    }

    bool hadNonForwardEffect = false;
    bool hadForwardEffect = false;
    std::vector<const cyime::Effect *> forwards;
    for (const auto &eff : reply.effects) {
        switch (eff.type) {
        case cyime::Effect::Type::Commit:
            if (!eff.text.empty()) {
                if (!replacing) {
                    const auto &around = ic->surroundingText();
                    st.commitStart.reset();
                    if (around.isValid() && around.anchor() == around.cursor()) {
                        st.commitStart = around.cursor();
                    }
                }
                st.committed = eff.text;
                ic->commitString(eff.text);
                hadNonForwardEffect = true;
            }
            break;
        case cyime::Effect::Type::DeleteSurrounding: {
            const int before = std::max(0, eff.before);
            const int after = std::max(0, eff.after);
            if (before + after > 0) {
                ic->deleteSurroundingText(-before, static_cast<unsigned int>(before + after));
                hadNonForwardEffect = true;
            }
            break;
        }
        case cyime::Effect::Type::Notify:
            if (!eff.text.empty() && ic->hasFocus()) {
                showInfo(ic, eff.text);
            }
            hadNonForwardEffect = true;
            break;
        case cyime::Effect::Type::ForwardKey:
            hadForwardEffect = true;
            forwards.push_back(&eff);
            break;
        default:
            break;
        }
    }

    st.snapshot = snap;

    const bool uiAfter = snap.editing || snap.composing || !snap.preedit.text.empty() || !snap.candidates.empty();
    bool consumed = hadNonForwardEffect || composingBefore || uiAfter;
    if (!hadNonForwardEffect && hadForwardEffect) {
        consumed = false;
    }

    updatePanel(ic, st, snap);

    if (consumed && !forwards.empty()) {
        const int t = event ? event->time() : 0;
        for (const auto *eff : forwards) {
            fcitx::Key fk;
            if (protocolToFcitxKey(eff->code, eff->mods, fk)) {
                ic->forwardKey(fk, eff->release, t);
            }
        }
    }
    if (consumed && event) {
        event->filterAndAccept();
    }
    return consumed;
}

void CyimeIme::selectCandidateGlobal(fcitx::InputContext *ic, int index) {
    if (!ic) {
        return;
    }
    IcState *st = findState(ic);
    if (!st || !st->engine || !st->engine->valid()) {
        return;
    }
    cyime::Reply reply = st->engine->selectCandidateGlobal(index);
    applyReply(ic, *st, reply, nullptr, nullptr);
}

void CyimeIme::activate(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) {
    fcitx::InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    ensureConfig();
    pruneStates();
    IcState *st = ensureState(ic);
    if (!st) {
        return;
    }
    st->hasPanel = false;
    (void)st;
}

void CyimeIme::deactivate(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) {
    cancelDictation();
    pressedKeys_.clear();
    if (auto *ui = instance_->addonManager().addon("cyime-ui", false)) {
        ui->call<fcitx::ICyimeUI::hideSymbolPanel>();
    }
    fcitx::InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    IcState *st = findState(ic);
    if (st && st->engine && st->engine->valid()) {
        st->engine->deactivate();
        st->commitStart.reset();
        st->committed.clear();
    }
    if (st) {
        clearPanel(ic, *st);
        st->snapshot = cyime::Snapshot{};
        st->shiftTapPending = false;
        st->shiftTapSym = FcitxKey_None;
        st->backspaceHoldConsumed = false;
    }
}

void CyimeIme::reset(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) {
    cancelDictation();
    pressedKeys_.clear();
    if (auto *ui = instance_->addonManager().addon("cyime-ui", false)) {
        ui->call<fcitx::ICyimeUI::hideSymbolPanel>();
    }
    fcitx::InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    IcState *st = findState(ic);
    if (!st) {
        return;
    }
    cyime::Reply reply;
    if (st->engine && st->engine->valid()) {
        reply = st->engine->deactivate();
        st->commitStart.reset();
        st->committed.clear();
    }
    clearPanel(ic, *st);
    st->snapshot = reply.ok ? reply.snapshot : cyime::Snapshot{};
    st->shiftTapPending = false;
    st->shiftTapSym = FcitxKey_None;
    st->backspaceHoldConsumed = false;
}

bool CyimeIme::matchesTrigger(const fcitx::KeyEvent &event) const {
    if (!triggerValid_) {
        return false;
    }
    if (event.key().sym() != triggerSym_) {
        return false;
    }
    const auto states = event.key().states();
    const auto mask = fcitx::KeyStates(fcitx::KeyState::Ctrl) | fcitx::KeyStates(fcitx::KeyState::Alt) |
                      fcitx::KeyStates(fcitx::KeyState::Shift) | fcitx::KeyStates(fcitx::KeyState::Super) |
                      fcitx::KeyStates(fcitx::KeyState::CapsLock);
    if (isModifierKeySym(triggerSym_)) {
        const auto own = modifierStatesForSym(triggerSym_);
        if (own == fcitx::KeyStates(fcitx::KeyState::NoState)) {
            return true;
        }
        const auto wanted = fcitx::KeyStates(triggerMods_) & mask;
        const auto actual = states & mask;
        return actual == wanted || actual == (wanted | own);
    }
    return (states & mask) == (triggerMods_ & mask);
}

void CyimeIme::scheduleHoldTimer(int delayMs) {
    cancelHoldTimer();
    holdTimer_ = instance_->eventLoop().addTimeEvent(
        CLOCK_MONOTONIC, fcitx::now(CLOCK_MONOTONIC) + static_cast<uint64_t>(delayMs) * 1000ULL, 0,
        [this](fcitx::EventSourceTime *, uint64_t) {
            if (holdTimer_) {
                staleTimers_.push_back(std::move(holdTimer_));
            }
            onHoldThreshold();
            return false;
        });
}

void CyimeIme::cancelHoldTimer() {
    holdTimer_.reset();
}

void CyimeIme::handleTriggerPress(fcitx::InputContext *ic, int64_t keyId) {
    if (triggerMode_ == "toggle") {
        if (!dictationActive_) {
            startDictation(uuidToHex(ic->uuid()));
        } else if (!dictationStopRequested_) {
            requestStopDictation();
        }
        return;
    }
    if (holdActive_) {
        return;
    }
    if (dictationActive_) {
        cancelDictation();
    }
    holdActive_ = true;
    holdThresholdFired_ = false;
    holdIcUuid_ = uuidToHex(ic->uuid());
    holdTriggerKeyId_ = keyId;
    scheduleHoldTimer(kHoldThresholdMs);
}

void CyimeIme::handleTriggerRelease() {
    if (triggerMode_ != "hold" || !holdActive_) {
        return;
    }
    holdActive_ = false;
    holdTriggerKeyId_ = 0;
    cancelHoldTimer();
    const bool thresholdFired = holdThresholdFired_;
    holdThresholdFired_ = false;
    if (thresholdFired) {
        requestStopDictation();
    }
}

bool CyimeIme::hasOtherKeysHeld() const {
    for (const auto &[keyId, sym] : pressedKeys_) {
        if (keyId == holdTriggerKeyId_) {
            continue;
        }
        if (isTriggerComboModifier(sym, triggerMods_)) {
            continue;
        }
        return true;
    }
    return false;
}

void CyimeIme::onHoldThreshold() {
    if (!holdActive_ || holdThresholdFired_) {
        return;
    }
    if (!triggerValid_ || triggerDownId_ != holdTriggerKeyId_ ||
        !pressedKeys_.count(holdTriggerKeyId_)) {
        handleTriggerRelease();
        return;
    }
    holdThresholdFired_ = true;
    fcitx::InputContext *ic = findInputContextByUuid(holdIcUuid_);
    if (!ic || !ic->hasFocus()) {
        holdActive_ = false;
        holdThresholdFired_ = false;
        holdTriggerKeyId_ = 0;
        return;
    }
    if (hasOtherKeysHeld()) {
        FCITX_INFO() << "cyime: voice hold suppressed by other held keys";
        holdActive_ = false;
        holdThresholdFired_ = false;
        holdTriggerKeyId_ = 0;
        return;
    }
    FCITX_INFO() << "cyime: voice hold threshold reached";
    startDictation(holdIcUuid_);
}

void CyimeIme::startDictation(const std::string &icUuid) {
    ++dictationEpoch_;
    const uint64_t epoch = dictationEpoch_;
    for (auto &ctx : workers_) {
        ctx->cancel.store(true);
    }
    dictationActive_ = true;
    dictationStopRequested_ = false;
    dictationSession_ = 0;
    dictationTargetUuid_ = icUuid;
    showDictationUi(true, "");
    spawnWorker(epoch, icUuid);
}

void CyimeIme::requestStopDictation() {
    if (!dictationActive_ || dictationStopRequested_) {
        return;
    }
    dictationStopRequested_ = true;
    for (auto &ctx : workers_) {
        if (ctx->epoch == dictationEpoch_) {
            ctx->stop.store(true);
        }
    }
}

void CyimeIme::cancelDictation() {
    hideDictationUi();
    triggerDownId_ = 0;
    ++dictationEpoch_;
    dictationActive_ = false;
    dictationStopRequested_ = false;
    dictationSession_ = 0;
    dictationTargetUuid_.clear();
    holdActive_ = false;
    holdThresholdFired_ = false;
    holdTriggerKeyId_ = 0;
    cancelHoldTimer();
    for (auto &ctx : workers_) {
        ctx->cancel.store(true);
    }
}

void CyimeIme::postDictationEvent(DictationEvent ev) {
    {
        std::lock_guard<std::mutex> lock(eventMutex_);
        pendingEvents_.push_back(std::move(ev));
    }
    wakeLoop();
}

void CyimeIme::wakeLoop() {
    if (wakeSourcePtr_) {
        wakeSourcePtr_->send();
    }
}

void CyimeIme::drainWorkerEvents() {
    applyPendingConfig();
    std::vector<DictationEvent> events;
    {
        std::lock_guard<std::mutex> lock(eventMutex_);
        events.swap(pendingEvents_);
    }
    for (const auto &ev : events) {
        processDictationEvent(ev);
    }
    reapWorkers();
}

void CyimeIme::reapWorkers() {
    for (auto it = workers_.begin(); it != workers_.end();) {
        if ((*it)->finished.load()) {
            if ((*it)->thread.joinable()) {
                (*it)->thread.join();
            }
            it = workers_.erase(it);
        } else {
            ++it;
        }
    }
}

void CyimeIme::processDictationEvent(const DictationEvent &ev) {
    if (ev.epoch != dictationEpoch_ || !dictationActive_) {
        return;
    }
    switch (ev.kind) {
    case DictationEvent::Started: {
        dictationSession_ = ev.sessionId;
        showDictationUi(true, "");
        break;
    }
    case DictationEvent::Partial:
        if (!ev.text.empty()) {
            showDictationUi(true, ev.text);
        }
        break;
    case DictationEvent::Final: {
        FCITX_INFO() << "cyime: dictation final";
        hideDictationUi();
        dictationActive_ = false;
        dictationStopRequested_ = false;
        dictationSession_ = 0;
        const std::string target = dictationTargetUuid_;
        dictationTargetUuid_.clear();
        fcitx::InputContext *ic = findInputContextByUuid(target);
        if (ic && ic->hasFocus() && !ev.text.empty()) {
            ic->commitString(ev.text);
        }
        break;
    }
    case DictationEvent::Failed: {
        FCITX_WARN() << "cyime: dictation failed";
        if (!ev.text.empty()) {
            setDictationErrorUi(ev.text);
            scheduleDictationUiHide(3000);
        } else {
            hideDictationUi();
        }
        dictationActive_ = false;
        dictationStopRequested_ = false;
        dictationSession_ = 0;
        dictationTargetUuid_.clear();
        break;
    }
    default:
        break;
    }
}

void CyimeIme::spawnWorker(uint64_t epoch, const std::string &icUuid) {
    reapWorkers();
    auto ctx = std::make_shared<WorkerCtx>();
    ctx->epoch = epoch;
    ctx->icUuid = icUuid;
    WorkerCtx *raw = ctx.get();
    workers_.push_back(ctx);
    raw->thread = std::thread([this, epoch, raw]() {
        dictationWorkerLoop(epoch, raw);
        raw->finished.store(true);
        wakeLoop();
    });
}

void CyimeIme::dictationWorkerLoop(uint64_t epoch, WorkerCtx *ctx) {
    auto post = [this, epoch](DictationEvent ev) {
        ev.epoch = epoch;
        postDictationEvent(std::move(ev));
    };
    auto postFailed = [&post](const std::string &text) {
        DictationEvent ev;
        ev.kind = DictationEvent::Failed;
        ev.text = text;
        post(std::move(ev));
    };
    // An out-of-date key binding must never start a recorder before the daemon
    // has verified speech.enabled and successfully opened the session.
    cyime::ipc::ControlClient client;
    const auto startDeadline = std::chrono::steady_clock::now() +
                               std::chrono::milliseconds(kDictationStartTimeoutMs);
    cyime::ipc::ControlReply start;
    while (!ctx->cancel.load() && !ctx->stop.load()) {
        start = client.dictationStart("dictation", "", 1500, &ctx->cancel);
        if (start.ok || start.errCode != "busy" || start.errMessage != "speech_model_loading" ||
            std::chrono::steady_clock::now() >= startDeadline) {
            break;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }
    const uint64_t session = start.payloadU64("session_id", 0);
    if (ctx->cancel.load() || ctx->stop.load() || !start.ok || !session) {
        if (session) {
            client.dictationCancel(session, 300, nullptr);
        }
        if (!ctx->cancel.load()) {
            postFailed(ctx->stop.load() ? "" : "语音输入启动失败，请检查语音开关和模型");
        }
        return;
    }
    const auto seconds = std::clamp<uint64_t>(start.payloadU64("max_seconds", 60), 1, 600);
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(seconds);
    MicProcess mic;
    std::string micCommand;
    if (!startMicrophone(mic, micCommand)) {
        client.dictationCancel(session, 300, nullptr);
        postFailed("语音输入启动失败：无法启动麦克风采集");
        return;
    }
    FCITX_INFO() << "cyime: dictation microphone started via" << micCommand;
    // Stop the child even if an IPC send or recognition blocks. The guard owns
    // the PID until its watchdog has joined, so a recycled PID is never signalled.
    struct Recorder {
        MicProcess &mic;
        std::jthread watchdog;
        void stop() {
            if (watchdog.joinable()) {
                watchdog.request_stop();
                watchdog.join();
            }
            stopMicrophone(mic);
        }
        ~Recorder() { stop(); }
    } recorder{mic, std::jthread([pid = mic.pid, deadline, ctx](std::stop_token token) {
        while (!token.stop_requested()) {
            if (ctx->cancel.load() || ctx->stop.load() ||
                std::chrono::steady_clock::now() >= deadline) {
                ctx->stop.store(true);
                kill(pid, SIGTERM);
                return;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
    })};
    std::vector<uint8_t> pending;
    pending.reserve(kMicChunkBytes * 2);
    {
        DictationEvent ev;
        ev.kind = DictationEvent::Started;
        ev.sessionId = session;
        post(std::move(ev));
    }

    bool terminal = false;
    bool gotEvents = false;
    auto handleEvents = [&](const cyime::ipc::ControlReply &reply) {
        if (!reply.payload || reply.payloadType() != "dictation_events") {
            return;
        }
        json_object *events = nullptr;
        if (!json_object_object_get_ex(reply.payload.get(), "events", &events) || !events ||
            json_object_get_type(events) != json_type_array) {
            return;
        }
        const size_t n = json_object_array_length(events);
        for (size_t i = 0; i < n; ++i) {
            json_object *item = json_object_array_get_idx(events, i);
            if (!item || json_object_get_type(item) != json_type_object) {
                continue;
            }
            const std::string type = jsonStringField(item, "type");
            if (type == "partial") {
                gotEvents = true;
                const std::string text = jsonStringField(item, "text");
                if (!text.empty()) {
                    DictationEvent ev;
                    ev.kind = DictationEvent::Partial;
                    ev.text = text;
                    post(std::move(ev));
                }
            } else if (type == "final") {
                DictationEvent ev;
                ev.kind = DictationEvent::Final;
                ev.text = jsonStringField(item, "text");
                ev.sessionId = jsonU64Field(item, "session_id");
                post(std::move(ev));
                gotEvents = true;
                terminal = true;
                break;
            } else if (type == "error") {
                std::string msg = jsonStringField(item, "message");
                if (msg.empty()) {
                    msg = jsonStringField(item, "code");
                }
                DictationEvent ev;
                ev.kind = DictationEvent::Failed;
                ev.text = msg.empty() ? "语音输入出错" : ("语音输入出错：" + msg);
                post(std::move(ev));
                client.dictationCancel(session, 300, &ctx->cancel);
                gotEvents = true;
                terminal = true;
                break;
            } else if (type == "session_state" &&
                       (jsonStringField(item, "state") == "cancelled" ||
                        jsonStringField(item, "state") == "failed")) {
                postFailed("语音输入已取消或失败");
                terminal = true;
                return;
            } else if (type == "session_state" || type == "level") {
                gotEvents = true;
            }
        }
    };
    auto sendAudio = [&](const uint8_t *data, size_t len) -> bool {
        if (len == 0) {
            return true;
        }
        auto resp = client.dictationChunk(session, base64Encode(data, len), 1500, &ctx->cancel);
        if (!resp.ok) {
            if (!ctx->cancel.load()) {
                postFailed(resp.errMessage.empty() ? "语音输入中断" : ("语音输入中断：" + resp.errMessage));
            }
            return false;
        }
        handleEvents(resp);
        return !terminal;
    };

    bool stopSent = false;
    bool stopReplyLost = false;
    std::string stopError;
    std::chrono::steady_clock::time_point stopDeadline{};
    while (true) {
        if (ctx->cancel.load()) {
            recorder.stop();
            client.dictationCancel(session, 300, nullptr);
            return;
        }
        if (!stopSent && std::chrono::steady_clock::now() >= deadline) {
            ctx->stop.store(true);
        }
        if (ctx->stop.load() && !stopSent) {
            if (std::chrono::steady_clock::now() >= deadline) {
                FCITX_INFO() << "cyime: dictation recording limit reached";
            }
            uint8_t drain[4096];
            if (mic.fd >= 0) {
                for (;;) {
                    const ssize_t n = read(mic.fd, drain, sizeof(drain));
                    if (n > 0) {
                        pending.insert(pending.end(), drain, drain + n);
                        continue;
                    }
                    if (n < 0 && errno == EINTR) {
                        continue;
                    }
                    break;
                }
            }
            recorder.stop();
            while (pending.size() >= kMicChunkBytes) {
                if (!sendAudio(pending.data(), kMicChunkBytes)) {
                    if (!terminal) {
                        client.dictationCancel(session, 300, nullptr);
                    }
                    return;
                }
                pending.erase(pending.begin(),
                              pending.begin() + static_cast<std::ptrdiff_t>(kMicChunkBytes));
            }
            if (!pending.empty()) {
                if (pending.size() % 2 != 0) {
                    pending.push_back(0);
                }
                if (!sendAudio(pending.data(), pending.size())) {
                    if (!terminal) {
                        client.dictationCancel(session, 300, nullptr);
                    }
                    return;
                }
                pending.clear();
            }
            stopSent = true;
            stopDeadline = std::chrono::steady_clock::now() + std::chrono::seconds(45);
            auto stopResp = client.dictationStop(session, 15000, &ctx->cancel);
            if (stopResp.ok) {
                handleEvents(stopResp);
                if (terminal) {
                    return;
                }
            } else {
                stopReplyLost = true;
                stopError = stopResp.errMessage.empty() ? "语音输入停止失败"
                                                        : ("语音输入停止失败：" + stopResp.errMessage);
                FCITX_WARN() << "cyime: dictation stop not confirmed, keep polling";
            }
        }
        if (!stopSent && mic.fd >= 0) {
            struct pollfd pfd {
                mic.fd, POLLIN, 0
            };
            const int pr = ::poll(&pfd, 1, 40);
            if (pr > 0 && (pfd.revents & (POLLIN | POLLHUP | POLLERR))) {
                uint8_t buf[4096];
                const ssize_t n = read(mic.fd, buf, sizeof(buf));
                if (n > 0) {
                    pending.insert(pending.end(), buf, buf + n);
                    while (pending.size() >= kMicChunkBytes) {
                        if (!sendAudio(pending.data(), kMicChunkBytes)) {
                            if (!terminal) {
                                recorder.stop();
                                client.dictationCancel(session, 300, nullptr);
                            }
                            return;
                        }
                        pending.erase(pending.begin(),
                                      pending.begin() + static_cast<std::ptrdiff_t>(kMicChunkBytes));
                    }
                } else if (ctx->stop.load() || ctx->cancel.load()) {
                    continue;
                } else if (n == 0 || (n < 0 && errno != EAGAIN && errno != EINTR)) {
                    recorder.stop();
                    client.dictationCancel(session, 300, nullptr);
                    postFailed("语音输入中断：麦克风采集中断");
                    return;
                }
            }
        }
        if (stopSent && std::chrono::steady_clock::now() > stopDeadline) {
            if (!ctx->cancel.load()) {
                postFailed(stopError.empty() ? "语音输入超时" : stopError);
            }
            return;
        }
        gotEvents = false;
        auto poll = client.dictationPoll(session, stopReplyLost ? 1000 : 300, &ctx->cancel);
        if (ctx->cancel.load()) {
            recorder.stop();
            client.dictationCancel(session, 300, nullptr);
            return;
        }
        if (!poll.ok) {
            if (poll.transportError && stopSent && std::chrono::steady_clock::now() < stopDeadline) {
                // The daemon may still be finishing the final transcription; reconnect and poll again.
                std::this_thread::sleep_for(std::chrono::milliseconds(50));
                continue;
            }
            if (!ctx->cancel.load()) {
                postFailed(poll.errMessage.empty() ? "语音输入中断" : ("语音输入中断：" + poll.errMessage));
            }
            return;
        }
        handleEvents(poll);
        if (terminal) {
            return;
        }
        if (stopSent && !gotEvents) {
            std::this_thread::sleep_for(std::chrono::milliseconds(30));
        }
    }
}

void CyimeIme::keyEvent(const fcitx::InputMethodEntry &, fcitx::KeyEvent &event) {
    fcitx::InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    const bool release = event.isRelease();
    const fcitx::KeySym sym = event.key().sym();
    const fcitx::Key &rawKey = event.rawKey();
    const int64_t rawKeyId = keyEventId(rawKey);
    if (release) {
        pressedKeys_.erase(rawKeyId);
    } else if (rawKey.sym() != FcitxKey_None && rawKey.sym() != FcitxKey_VoidSymbol) {
        pressedKeys_[rawKeyId] = rawKey.sym();
    }

    // A modifier may be released first. Never re-match the original chord on key-up.
    if (release && holdActive_ && rawKeyId != holdTriggerKeyId_ &&
        isTriggerComboModifier(rawKey.sym(), triggerMods_)) {
        handleTriggerRelease();
    }
    const bool triggerReleased = release && triggerDownId_ && rawKeyId == triggerDownId_;
    if (triggerReleased || (!release && matchesTrigger(event))) {
        FCITX_INFO() << "cyime: trigger key" << (release ? "release" : "press") << triggerSpec_;
        if (!release) {
            if (!triggerDownId_) {
                handleTriggerPress(ic, rawKeyId);
                triggerDownId_ = rawKeyId;
            } else if (triggerMode_ == "hold" && holdThresholdFired_) {
                event.filterAndAccept();
                return;
            }
        } else {
            triggerDownId_ = 0;
            handleTriggerRelease();
        }
        // Hold-mode trigger events pass through: before the hold threshold fires the key
        // keeps its normal function (e.g. Ctrl in Ctrl+C), and a balanced release must
        // reach the client after the threshold fires. Toggle mode consumes its shortcut.
        if (triggerMode_ != "hold") {
            event.filterAndAccept();
        }
        return;
    }
    if (release) {
        if (sym == FcitxKey_BackSpace) {
            if (IcState *st = findState(ic)) {
                st->backspaceHoldConsumed = false;
            }
        }
        if (keyDownSeen_ && lastDownKey_ == event.rawKey()) {
            keyDownSeen_ = false;
        }
        // The engine ignores release events; skip the JSON/FFI round-trip on this hot path.
        return;
    }

    if (sym == FcitxKey_Escape && (dictationActive_ || holdActive_)) {
        cancelDictation();
    }

    cyime::KeyInput ki;
    if (!buildKeyInput(event, ki)) {
        return;
    }

    bool isRepeat = event.rawKey().states().test(fcitx::KeyState::Repeat);
    if (!isRepeat && keyDownSeen_ && lastDownKey_ == event.rawKey() && event.time() > lastDownTime_ &&
        event.time() - lastDownTime_ <= 80) {
        isRepeat = true;
    }
    keyDownSeen_ = true;
    lastDownKey_ = event.rawKey();
    lastDownTime_ = event.time();
    ki.repeat = isRepeat;

    IcState *st = ensureState(ic);
    if (!st || !st->engine || !st->engine->valid()) {
        return;
    }
    cyime::Reply reply = st->engine->key(ki);
    const bool consumed = applyReply(ic, *st, reply, &event, &ki);
    if (sym == FcitxKey_BackSpace) {
        if (consumed) {
            st->backspaceHoldConsumed = true;
        } else if (st->backspaceHoldConsumed) {
            event.filterAndAccept();
        }
    } else {
        st->backspaceHoldConsumed = false;
    }
}

class CyimeAddonFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override {
        return new CyimeIme(manager->instance());
    }
};

FCITX_ADDON_FACTORY_V2(cyime, CyimeAddonFactory)
