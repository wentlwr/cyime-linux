#include "cyime_engine.hpp"

#include <cstdio>
#include <memory>
#include <string>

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

void printReply(const char *label, const cyime::Reply &r) {
    std::printf("  [%s] ok=%d accepted=%d schema=%s composing=%d input_code='%s' preedit='%s' "
                "candidates=%zu page=%d/%d effects=%zu",
                label, r.ok ? 1 : 0, r.accepted ? 1 : 0, r.snapshot.schema_id.c_str(),
                r.snapshot.composing ? 1 : 0, r.snapshot.input_code.c_str(),
                r.snapshot.preedit.text.c_str(), r.snapshot.candidates.size(), r.snapshot.page.page,
                r.snapshot.page.total, r.effects.size());
    for (const auto &e : r.effects) {
        switch (e.type) {
        case cyime::Effect::Type::Commit:
            std::printf(" commit('%s')", e.text.c_str());
            break;
        case cyime::Effect::Type::ForwardKey:
            std::printf(" forward(%s%s)", e.code.c_str(), e.release ? ",release" : "");
            break;
        case cyime::Effect::Type::DeleteSurrounding:
            std::printf(" delete(%d,%d)", e.before, e.after);
            break;
        case cyime::Effect::Type::Notify:
            std::printf(" notify('%s')", e.text.c_str());
            break;
        default:
            std::printf(" other");
            break;
        }
    }
    std::printf("\n");
}

} // namespace

int main() {
    using namespace cyime;

    std::unique_ptr<Engine> engine = Engine::create(nullptr, "rime_ice");
    if (!engine || !engine->valid()) {
        std::printf("note: rime_ice is not ready, falling back to the default engine config\n");
        engine = Engine::create(nullptr, nullptr);
    }
    check(engine && engine->valid(), "engine created");
    if (!engine || !engine->valid()) {
        return 1;
    }

    const Snapshot initial = engine->snapshot();
    std::printf("  initial: revision=%llu schema='%s' kind='%s' rime_ready=%d ascii=%d full_width=%d\n",
                static_cast<unsigned long long>(initial.revision), initial.schema_id.c_str(),
                initial.schema_kind.c_str(), initial.rime_ready ? 1 : 0, initial.ascii_mode ? 1 : 0,
                initial.full_width ? 1 : 0);
    check(!initial.schema_id.empty(), "snapshot parsed with non-empty schema_id");

    Reply r = engine->keyJson(R"({"code":"n","mods":[]})");
    printReply("n", r);
    check(r.ok && r.accepted, "key n accepted");
    check(r.snapshot.revision >= initial.revision, "revision monotonic");

    r = engine->key(KeyInput{"i", {}, false, false});
    printReply("i", r);
    check(r.ok && r.accepted, "key i accepted");

    r = engine->key(KeyInput{"space", {}, false, false});
    printReply("space", r);
    check(r.ok && r.accepted, "space accepted");

    r = engine->escape();
    printReply("escape", r);
    check(r.ok && r.accepted, "escape accepted");
    check(!r.snapshot.composing, "escape clears composing");
    check(r.snapshot.preedit.text.empty() || !r.snapshot.composing, "escape clears preedit or leaves non-composing");

    r = engine->selectCandidateGlobal(0);
    printReply("select0", r);
    check(r.ok, "select_candidate command ok");

    r = engine->page(1);
    printReply("page+1", r);
    check(r.ok, "page command ok");

    r = engine->commandJson(R"({"type":"escape"})");
    check(r.ok, "commandJson escape ok");

    r = engine->key(KeyInput{"a", {}, true, false});
    printReply("a-release", r);
    check(r.ok, "release key ok");

    r = engine->keyJson("not json");
    check(!r.ok, "invalid key json rejected");

    const std::string stats = engine->statsJson();
    check(!stats.empty() && stats.find('{') != std::string::npos, "stats json non-empty");

    // Punctuation in non-composing state should produce a commit in full-width or
    // half-width form depending on config; print it for inspection.
    r = engine->key(KeyInput{"!", {}, false, false});
    printReply("!", r);
    check(r.ok, "punctuation key ok");

    // ASCII toggle command, then a plain letter should commit or forward.
    r = engine->commandJson(R"({"type":"toggle_mode","mode":"ascii"})");
    printReply("toggle_mode ascii", r);
    check(r.ok, "toggle_mode ascii command ok");
    r = engine->key(KeyInput{"a", {}, false, false});
    printReply("a(ascii)", r);
    check(r.ok, "ascii key ok");

    r = engine->key(KeyInput{"BackSpace", {}, false, false});
    printReply("BackSpace", r);
    check(r.ok, "BackSpace key ok");

    if (gFailures == 0) {
        std::printf("engine_smoke: PASS\n");
        return 0;
    }
    std::printf("engine_smoke: %d failure(s)\n", gFailures);
    return 1;
}
