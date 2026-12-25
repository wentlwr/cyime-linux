#include "cyime_engine.hpp"

#include <json-c/json.h>

#include <algorithm>
#include <climits>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <utility>

namespace cyime {

namespace {

struct JsonDeleter {
    void operator()(json_object *o) const {
        if (o) {
            json_object_put(o);
        }
    }
};
using JsonPtr = std::unique_ptr<json_object, JsonDeleter>;

json_object *getField(json_object *obj, const char *key) {
    json_object *v = nullptr;
    if (!obj || !json_object_is_type(obj, json_type_object)) {
        return nullptr;
    }
    if (!json_object_object_get_ex(obj, key, &v)) {
        return nullptr;
    }
    return v;
}

std::string getString(json_object *obj, const char *key, const std::string &def = std::string()) {
    json_object *v = getField(obj, key);
    if (v && json_object_is_type(v, json_type_string)) {
        return json_object_get_string(v);
    }
    return def;
}

std::optional<std::string> getOptString(json_object *obj, const char *key) {
    json_object *v = getField(obj, key);
    if (v && json_object_is_type(v, json_type_string)) {
        return std::string(json_object_get_string(v));
    }
    return std::nullopt;
}

bool getBool(json_object *obj, const char *key, bool def = false) {
    json_object *v = getField(obj, key);
    if (!v) {
        return def;
    }
    if (json_object_is_type(v, json_type_boolean)) {
        return json_object_get_boolean(v) != 0;
    }
    return def;
}

int getInt(json_object *obj, const char *key, int def = 0) {
    json_object *v = getField(obj, key);
    if (!v) {
        return def;
    }
    if (json_object_is_type(v, json_type_int)) {
        const int64_t n = json_object_get_int64(v);
        if (n > INT_MAX) {
            return INT_MAX;
        }
        if (n < INT_MIN) {
            return INT_MIN;
        }
        return static_cast<int>(n);
    }
    if (json_object_is_type(v, json_type_double)) {
        const double d = json_object_get_double(v);
        if (!std::isfinite(d)) {
            return def;
        }
        if (d >= static_cast<double>(INT_MAX)) {
            return INT_MAX;
        }
        if (d <= static_cast<double>(INT_MIN)) {
            return INT_MIN;
        }
        return static_cast<int>(d);
    }
    return def;
}

uint64_t getU64(json_object *obj, const char *key, uint64_t def = 0) {
    json_object *v = getField(obj, key);
    if (v && json_object_is_type(v, json_type_int)) {
        int64_t n = json_object_get_int64(v);
        return n < 0 ? def : static_cast<uint64_t>(n);
    }
    return def;
}

std::vector<std::string> getStringArray(json_object *obj, const char *key) {
    std::vector<std::string> out;
    json_object *v = getField(obj, key);
    if (!v || !json_object_is_type(v, json_type_array)) {
        return out;
    }
    size_t n = json_object_array_length(v);
    for (size_t i = 0; i < n; ++i) {
        json_object *item = json_object_array_get_idx(v, i);
        if (item && json_object_is_type(item, json_type_string)) {
            out.emplace_back(json_object_get_string(item));
        }
    }
    return out;
}

std::string strOrThrow(json_object *obj, const char *key, const std::string &fallback = std::string()) {
    return getString(obj, key, fallback);
}

Snapshot parseSnapshot(json_object *snap) {
    Snapshot out;
    if (!snap || !json_object_is_type(snap, json_type_object)) {
        return out;
    }
    out.revision = getU64(snap, "revision", 0);
    out.context_id = getU64(snap, "context_id", 0);
    out.schema_id = strOrThrow(snap, "schema_id");
    out.schema_name = strOrThrow(snap, "schema_name");
    out.schema_kind = strOrThrow(snap, "schema_kind");
    out.ascii_mode = getBool(snap, "ascii_mode", false);
    out.full_width = getBool(snap, "full_width", false);
    out.simplified_chinese = getBool(snap, "simplified_chinese", false);
    out.emoji_enabled = getBool(snap, "emoji_enabled", false);
    out.composing = getBool(snap, "composing", false);
    out.editing = json_object_is_type(getField(snap, "sentence_editor"), json_type_object);
    out.input_code = strOrThrow(snap, "input_code");

    if (json_object *pre = getField(snap, "preedit")) {
        out.preedit.text = strOrThrow(pre, "text");
        out.preedit.caret = getInt(pre, "caret", 0);
        out.preedit.style = getString(pre, "style", "hidden");
        out.preedit.show_code_in_bar = getBool(pre, "show_code_in_bar", false);
    }

    if (json_object *cands = getField(snap, "candidates")) {
        if (json_object_is_type(cands, json_type_array)) {
            size_t n = json_object_array_length(cands);
            out.candidates.reserve(n);
            for (size_t i = 0; i < n; ++i) {
                json_object *c = json_object_array_get_idx(cands, i);
                if (!c || !json_object_is_type(c, json_type_object)) {
                    continue;
                }
                Candidate cand;
                cand.text = strOrThrow(c, "text");
                cand.comment = getOptString(c, "comment");
                cand.label = getOptString(c, "label");
                auto action = getOptString(c, "action");
                cand.selectable = !(action && *action == "separator");
                out.candidates.push_back(std::move(cand));
            }
        }
    }

    out.highlight = getInt(snap, "highlight", 0);

    if (json_object *page = getField(snap, "page")) {
        out.page.page = getInt(page, "page", 0);
        out.page.page_size = std::clamp(getInt(page, "page_size", 5), 1, 20);
        out.page.total = getInt(page, "total", 0);
        out.page.has_prev = getBool(page, "has_prev", false);
        out.page.has_next = getBool(page, "has_next", false);
    }

    if (json_object *aux = getField(snap, "aux")) {
        out.aux.open = getBool(aux, "open", false);
        out.aux.kind = getString(aux, "kind", "none");
        out.aux.label = strOrThrow(aux, "label");
        out.aux.active_filter = getOptString(aux, "active_filter");
    }

    out.sentence_rescore_allowed = getBool(snap, "sentence_rescore_allowed", false);
    out.rime_ready = getBool(snap, "rime_ready", false);

    if (json_object *msgs = getField(snap, "status_messages")) {
        if (json_object_is_type(msgs, json_type_array)) {
            size_t n = json_object_array_length(msgs);
            for (size_t i = 0; i < n; ++i) {
                json_object *m = json_object_array_get_idx(msgs, i);
                if (!m || !json_object_is_type(m, json_type_object)) {
                    continue;
                }
                StatusMessage sm;
                sm.text = strOrThrow(m, "text");
                sm.level = getString(m, "level", "info");
                out.status_messages.push_back(std::move(sm));
            }
        }
    }
    return out;
}

std::vector<Effect> parseEffects(json_object *arr) {
    std::vector<Effect> out;
    if (!arr || !json_object_is_type(arr, json_type_array)) {
        return out;
    }
    size_t n = json_object_array_length(arr);
    for (size_t i = 0; i < n; ++i) {
        json_object *e = json_object_array_get_idx(arr, i);
        if (!e || !json_object_is_type(e, json_type_object)) {
            continue;
        }
        Effect eff;
        std::string type = getString(e, "type");
        if (type == "commit") {
            eff.type = Effect::Type::Commit;
            eff.text = strOrThrow(e, "text");
            eff.source = getString(e, "source", "engine");
        } else if (type == "delete_surrounding") {
            eff.type = Effect::Type::DeleteSurrounding;
            eff.before = getInt(e, "before", 0);
            eff.after = getInt(e, "after", 0);
        } else if (type == "forward_key") {
            eff.type = Effect::Type::ForwardKey;
            eff.code = strOrThrow(e, "code");
            eff.mods = getStringArray(e, "mods");
            eff.release = getBool(e, "release", false);
            eff.repeat = getBool(e, "repeat", false);
        } else if (type == "notify") {
            eff.type = Effect::Type::Notify;
            eff.text = strOrThrow(e, "text");
            eff.level = getString(e, "level", "info");
        }
        out.push_back(std::move(eff));
    }
    return out;
}

std::string takeString(char *s) {
    if (!s) {
        return std::string();
    }
    std::string out(s);
    cyime_string_free(s);
    return out;
}

Reply parseReplyJson(const std::string &json) {
    Reply reply;
    JsonPtr root(json_tokener_parse(json.c_str()));
    if (!root || !json_object_is_type(root.get(), json_type_object)) {
        reply.error = "invalid engine reply json";
        return reply;
    }
    if (json_object *ok = getField(root.get(), "ok")) {
        if (json_object_is_type(ok, json_type_boolean) && json_object_get_boolean(ok) == 0) {
            reply.error = getString(root.get(), "error", "engine error");
            return reply;
        }
    }
    if (json_object *err = getField(root.get(), "error")) {
        if (json_object_is_type(err, json_type_string)) {
            reply.error = json_object_get_string(err);
            return reply;
        }
    }
    reply.ok = true;
    reply.accepted = getBool(root.get(), "accepted", true);
    if (json_object *snap = getField(root.get(), "snapshot")) {
        reply.snapshot = parseSnapshot(snap);
    }
    if (json_object *effs = getField(root.get(), "effects")) {
        reply.effects = parseEffects(effs);
    }
    return reply;
}

} // namespace

std::string escapeJson(const std::string &in) {
    std::string out;
    out.reserve(in.size() + 8);
    for (unsigned char c : in) {
        switch (c) {
        case '"':
            out += "\\\"";
            break;
        case '\\':
            out += "\\\\";
            break;
        case '\n':
            out += "\\n";
            break;
        case '\r':
            out += "\\r";
            break;
        case '\t':
            out += "\\t";
            break;
        default:
            if (c < 0x20) {
                char buf[8];
                std::snprintf(buf, sizeof(buf), "\\u%04x", c);
                out += buf;
            } else {
                out.push_back(static_cast<char>(c));
            }
        }
    }
    return out;
}

void Engine::preload() {
    cyime_engine_preload();
}

std::unique_ptr<Engine> Engine::create(const char *config_json, const char *schema) {
    CyimeEngine *impl = cyime_engine_new(config_json, schema);
    if (!impl) {
        return nullptr;
    }
    return std::unique_ptr<Engine>(new Engine(impl));
}

Reply Engine::commandJson(const std::string &json) {
    if (!impl_) {
        Reply r;
        r.error = "engine not initialized";
        return r;
    }
    return parseReplyJson(takeString(cyime_engine_command_json(impl_.get(), json.c_str())));
}

Reply Engine::keyJson(const std::string &json) {
    if (!impl_) {
        Reply r;
        r.error = "engine not initialized";
        return r;
    }
    return parseReplyJson(takeString(cyime_engine_key_json(impl_.get(), json.c_str())));
}

Reply Engine::key(const KeyInput &key) {
    std::string json = "{\"type\":\"key\",\"code\":\"" + escapeJson(key.code) + "\",\"mods\":[";
    for (size_t i = 0; i < key.mods.size(); ++i) {
        if (i) {
            json += ",";
        }
        json += "\"" + escapeJson(key.mods[i]) + "\"";
    }
    json += "]";
    if (key.release) {
        json += ",\"release\":true";
    }
    if (key.repeat) {
        json += ",\"repeat\":true";
    }
    json += "}";
    return commandJson(json);
}

Reply Engine::selectCandidateGlobal(int index) {
    return commandJson("{\"type\":\"select_candidate_global\",\"index\":" + std::to_string(index) + "}");
}

Reply Engine::selectCandidate(int pageIndex) {
    return commandJson("{\"type\":\"select_candidate\",\"index\":" + std::to_string(pageIndex) + "}");
}

Reply Engine::page(int delta) {
    return commandJson("{\"type\":\"page\",\"delta\":" + std::to_string(delta) + "}");
}

Reply Engine::escape() {
    return commandJson("{\"type\":\"escape\"}");
}

Reply Engine::commitRawInput() {
    return commandJson("{\"type\":\"commit_raw_input\"}");
}

Reply Engine::deactivate() {
    return commandJson("{\"type\":\"deactivate\"}");
}

Snapshot Engine::snapshot() {
    if (!impl_) {
        return Snapshot{};
    }
    return parseSnapshotJson(takeString(cyime_engine_snapshot_json(impl_.get())));
}

Snapshot Engine::parseSnapshotJson(const std::string &json) {
    JsonPtr root(json_tokener_parse(json.c_str()));
    if (!root) {
        return Snapshot{};
    }
    return parseSnapshot(root.get());
}

std::optional<Snapshot> Engine::setSchema(const std::string &schema) {
    if (!impl_) {
        return std::nullopt;
    }
    Reply r = parseReplyJson(takeString(cyime_engine_set_schema(impl_.get(), schema.c_str())));
    if (!r.ok) {
        return std::nullopt;
    }
    return r.snapshot;
}

bool Engine::reloadConfig(const std::string &config_json) {
    if (!impl_) {
        return false;
    }
    Reply r = parseReplyJson(takeString(cyime_engine_reload_config(impl_.get(), config_json.c_str())));
    return r.ok && r.accepted;
}

std::string Engine::statsJson() {
    if (!impl_) {
        return "{}";
    }
    return takeString(cyime_engine_stats_json(impl_.get()));
}

} // namespace cyime
