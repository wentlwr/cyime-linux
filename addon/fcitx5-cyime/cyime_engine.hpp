#ifndef CYIME_ADDON_CYIME_ENGINE_HPP
#define CYIME_ADDON_CYIME_ENGINE_HPP

#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "cyime_engine_ffi.h"

namespace cyime {

struct KeyInput {
    std::string code;
    std::vector<std::string> mods;
    bool release = false;
    bool repeat = false;
};

struct Candidate {
    std::string text;
    std::optional<std::string> comment;
    std::optional<std::string> label;
    bool selectable = true;
};

struct Preedit {
    std::string text;
    int caret = 0;
    std::string style = "hidden";
    bool show_code_in_bar = false;
};

struct Page {
    int page = 0;
    int page_size = 5;
    int total = 0;
    bool has_prev = false;
    bool has_next = false;
};

struct Aux {
    bool open = false;
    std::string kind;
    std::string label;
    std::optional<std::string> active_filter;
};

struct StatusMessage {
    std::string text;
    std::string level = "info";
};

struct Snapshot {
    uint64_t revision = 0;
    uint64_t context_id = 0;
    std::string schema_id;
    std::string schema_name;
    std::string schema_kind;
    bool ascii_mode = false;
    bool full_width = false;
    bool simplified_chinese = false;
    bool emoji_enabled = false;
    bool composing = false;
    bool editing = false;
    std::string input_code;
    Preedit preedit;
    std::vector<Candidate> candidates;
    int highlight = 0;
    Page page;
    Aux aux;
    bool sentence_rescore_allowed = false;
    bool rime_ready = false;
    std::vector<StatusMessage> status_messages;
};

struct Effect {
    enum class Type { Commit, DeleteSurrounding, ForwardKey, Notify, Unknown };
    Type type = Type::Unknown;
    std::string text;
    std::string source;
    std::string level;
    int before = 0;
    int after = 0;
    std::string code;
    std::vector<std::string> mods;
    bool release = false;
    bool repeat = false;
};

struct Reply {
    bool ok = false;
    bool accepted = false;
    Snapshot snapshot;
    std::vector<Effect> effects;
    std::string error;
};

std::string escapeJson(const std::string &in);

class Engine {
public:
    Engine() = default;
    ~Engine() = default;
    Engine(Engine &&) noexcept = default;
    Engine &operator=(Engine &&) noexcept = default;
    Engine(const Engine &) = delete;
    Engine &operator=(const Engine &) = delete;

    static std::unique_ptr<Engine> create(const char *config_json, const char *schema);
    static void preload();

    bool valid() const { return impl_ != nullptr; }

    Reply key(const KeyInput &key);
    Reply keyJson(const std::string &json);
    Reply commandJson(const std::string &json);
    Reply selectCandidateGlobal(int index);
    Reply selectCandidate(int pageIndex);
    Reply page(int delta);
    Reply escape();
    Reply commitRawInput();
    Reply deactivate();

    Snapshot snapshot();
    std::optional<Snapshot> setSchema(const std::string &schema);
    bool reloadConfig(const std::string &config_json);
    std::string statsJson();

    static Snapshot parseSnapshotJson(const std::string &json);

private:
    struct Deleter {
        void operator()(CyimeEngine *e) const { cyime_engine_free(e); }
    };
    explicit Engine(CyimeEngine *impl) : impl_(impl) {}

    std::unique_ptr<CyimeEngine, Deleter> impl_;
};

} // namespace cyime

#endif
