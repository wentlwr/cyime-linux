// A minimal editor that sends actual Fcitx events and maintains surrounding text.
#include <fcitx/addonmanager.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/surroundingtext.h>
#include <fcitx-utils/event.h>
#include <fcitx-utils/utf8.h>
#include <cassert>
#include <cstdlib>
#include <deque>
#include <iostream>

using namespace fcitx;
class Editor final : public InputContext {
public:
    explicit Editor(Instance &instance) : InputContext(instance.inputContextManager(), "cyime-test") {
        created();
        setCapabilityFlags(CapabilityFlags(CapabilityFlag::SurroundingText) | CapabilityFlag::Preedit);
        focusIn();
        instance.setCurrentInputMethod("cyime");
        assert(instance.inputMethodEntry(this) && instance.inputMethodEntry(this)->uniqueName() == "cyime");
        sync();
    }
    ~Editor() override { focusOut(); destroy(); }
    const char *frontend() const override { return "cyime-test"; }

    std::string text;
    int deletions = 0;
    void sync() {
        unsigned n = utf8::length(text);
        surroundingText().setText(text, n, n);
        updateSurroundingText();
    }
    void commitStringImpl(const std::string &s) override { text += s; sync(); }
    void deleteSurroundingTextImpl(int offset, unsigned size) override {
        ++deletions;
        surroundingText().deleteText(offset, size);
        text = surroundingText().text();
        sync();
    }
    void forwardKeyImpl(const ForwardKeyEvent &) override {}
    void updatePreeditImpl() override {}
    bool send(KeySym sym, KeyStates mods = KeyStates(), bool release = false, int code = 0) {
        KeyEvent event(this, Key(sym, mods, code), release);
        return keyEvent(event);
    }
    bool tap(KeySym sym, KeyStates mods = KeyStates()) {
        bool result = send(sym, mods);
        send(sym, mods, true);
        return result;
    }
    void type(std::string_view input) {
        for (char c : input)
            tap(static_cast<KeySym>(c), c >= 'A' && c <= 'Z' ? KeyState::Shift : KeyState::NoState);
    }
    void display(bool visible) {
        type("zhongguo");
        auto &panel = inputPanel();
        auto list = panel.candidateList();
        assert(list && list->size() && list->candidate(0).text().toString() == "中国");
        assert(panel.preedit().toString() == (visible ? "zhongguo" : ""));
        assert(list->candidate(0).comment().toString() == (visible ? "zhong guo" : ""));
        reset();
    }
    void edits() {
        display(true);
        type("ni");
        assert(tap(FcitxKey_Return, KeyState::Ctrl));
        reset();
        type("hao");
        assert(inputPanel().preedit().toString() == "hao");
        reset();
        type("www.a.com/AbC?Key=VaL");
        tap(FcitxKey_Return);
        assert(text == "www.a.com/AbC?Key=VaL");
        text.clear();
        sync();
        type("nihao");
        tap(FcitxKey_space);
        tap(FcitxKey_comma);
        tap(FcitxKey_Return, KeyState::Ctrl);
        tap(FcitxKey_Return);
        assert(text == "你好，" && deletions == 0);
        for (int i = 0; i <= 4; ++i) {
            reset();
            text = "前";
            sync();
            type("nihao");
            tap(FcitxKey_space);
            assert(text == "前你好");
            assert(tap(FcitxKey_Return, KeyState::Ctrl));
            if (i == 0) surroundingText().setCursor(2, 2);
            if (i == 1) surroundingText().setCursor(3, 1);
            if (i == 2) { text = "前他好"; sync(); }
            if (i == 3) surroundingText().invalidate();
            auto original = text;
            tap(FcitxKey_Return);
            assert(deletions == (i == 4) && text == original);
        }
    }
};

int main(int argc, char **argv) {
    Instance instance(argc, argv);
    instance.addonManager().registerDefaultLoader(nullptr);
    instance.initialize();
    instance.setRunning(true);
    Editor ic(instance);
    std::string test = getenv("CASE");
    using Action = std::function<void()>;
    std::deque<std::pair<int, Action>> steps;
    auto after = [&](int ms, Action f) { steps.emplace_back(ms, f); };
    auto ctrl = KeyStates(KeyState::Ctrl);
    auto chord = ctrl | (test == "shift" ? KeyState::Shift : KeyState::Alt);
    auto start = [&]{ ic.send(FcitxKey_Control_L); ic.send(FcitxKey_F12, ctrl, false, 96); };
    auto releaseCtrl = [&]{ ic.send(FcitxKey_Control_L, ctrl, true); };
    auto releaseKey = [&]{ ic.send(FcitxKey_F12, KeyStates(), true, 96); };
    after(450, [&] {
        if (test == "edit") ic.edits();
        if (test == "hidden") ic.display(false);
        if (test == "disabled") ic.tap(FcitxKey_F8);
        if (test == "disabled" || test == "short") start();
        if (test == "toggle" || test == "timeout") ic.tap(FcitxKey_F8);
        if (test == "hold" || test == "upper" || test == "shift")
            ic.send(test != "hold" ? FcitxKey_V : FcitxKey_v, chord, false, 55);
    });
    if (test == "short") {
        after(190, [&]{ releaseCtrl(); releaseKey(); });
        after(900, start);
        after(190, [&]{ ic.send(FcitxKey_F12, ctrl, true, 96); releaseCtrl(); });
    }
    if (test == "disabled") after(1100, [&]{ releaseCtrl(); releaseKey(); ic.tap(FcitxKey_F8); });
    if (test == "hold" || test == "upper" || test == "shift")
        after(1300, [&]{ ic.send(FcitxKey_v, KeyStates(), true, 55); });
    if (test == "toggle") after(600, [&]{ ic.tap(FcitxKey_F8); });
    after(test == "timeout" ? 6000 : 950, [&] {
        if (test == "hold" || test == "upper" || test == "shift" || test == "toggle" || test == "timeout")
            assert(ic.text == getenv("CYIME_FIXTURE_TEXT"));
        if (test == "short" || test == "disabled") assert(ic.text.empty());
    });
    auto &loop = instance.eventLoop();
    auto timer = loop.addTimeEvent(CLOCK_MONOTONIC, now(CLOCK_MONOTONIC) + steps.front().first * 1000, 0,
        [&](EventSourceTime *source, uint64_t) {
            steps.front().second();
            steps.pop_front();
            if (steps.empty()) { loop.exit(); return false; }
            source->setTime(now(CLOCK_MONOTONIC) + steps.front().first * 1000);
            source->setOneShot();
            return true;
        });
    loop.exec();
    assert(steps.empty());
}
