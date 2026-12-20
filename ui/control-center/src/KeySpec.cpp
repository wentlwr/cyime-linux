#include "KeySpec.h"

#include <QHash>
#include <QStringList>

namespace {

const QHash<QString, QString> &namedKeyTable()
{
    static const QHash<QString, QString> t = {
        {"BackSpace", "BackSpace"}, {"Backspace", "BackSpace"}, {"backspace", "BackSpace"},
        {"Tab", "Tab"}, {"tab", "Tab"},
        {"Return", "Return"}, {"Enter", "Return"}, {"return", "Return"}, {"enter", "Return"},
        {"Escape", "Escape"}, {"Esc", "Escape"}, {"escape", "Escape"}, {"esc", "Escape"},
        {"Delete", "Delete"}, {"delete", "Delete"},
        {"Insert", "Insert"}, {"insert", "Insert"},
        {"Home", "Home"}, {"home", "Home"},
        {"End", "End"}, {"end", "End"},
        {"Page_Up", "Page_Up"}, {"Prior", "Page_Up"}, {"PageUp", "Page_Up"}, {"pageup", "Page_Up"},
        {"Page_Down", "Page_Down"}, {"Next", "Page_Down"}, {"PageDown", "Page_Down"}, {"pagedown", "Page_Down"},
        {"Left", "Left"}, {"left", "Left"}, {"Right", "Right"}, {"right", "Right"},
        {"Up", "Up"}, {"up", "Up"}, {"Down", "Down"}, {"down", "Down"},
        {"space", "space"}, {"Space", "space"},
        {"F1", "F1"}, {"F2", "F2"}, {"F3", "F3"}, {"F4", "F4"}, {"F5", "F5"}, {"F6", "F6"},
        {"F7", "F7"}, {"F8", "F8"}, {"F9", "F9"}, {"F10", "F10"}, {"F11", "F11"}, {"F12", "F12"},
        {"Alt_L", "Alt_L"}, {"Alt_L_Meta", "Alt_L"}, {"alt_l", "Alt_L"},
        {"Alt_R", "Alt_R"}, {"Alt_R_Meta", "Alt_R"}, {"alt_r", "Alt_R"},
        {"Control_L", "Control_L"}, {"Control_L_Meta", "Control_L"}, {"ctrl_l", "Control_L"},
        {"Control_R", "Control_R"}, {"Control_R_Meta", "Control_R"}, {"ctrl_r", "Control_R"},
        {"Shift_L", "Shift_L"}, {"shift_l", "Shift_L"},
        {"Shift_R", "Shift_R"}, {"shift_r", "Shift_R"},
        {"Super_L", "Super_L"}, {"super_l", "Super_L"},
        {"Super_R", "Super_R"}, {"super_r", "Super_R"},
        {"Pause", "Pause"}, {"pause", "Pause"},
        {"Scroll_Lock", "Scroll_Lock"}, {"ScrollLock", "Scroll_Lock"}, {"scrolllock", "Scroll_Lock"},
        {"Num_Lock", "Num_Lock"}, {"NumLock", "Num_Lock"},
        {"Caps_Lock", "Caps_Lock"}, {"CapsLock", "Caps_Lock"},
        {"Menu", "Menu"}, {"menu", "Menu"},
        {"Print", "Print"}, {"Print_Sys_Req", "Print"},
        {"minus", "minus"}, {"Minus", "minus"},
        {"plus", "plus"}, {"Plus", "plus"},
        {"equal", "equal"}, {"Equal", "equal"},
        {"bracketleft", "bracketleft"}, {"bracketright", "bracketright"},
        {"backslash", "backslash"}, {"semicolon", "semicolon"}, {"apostrophe", "apostrophe"},
        {"grave", "grave"}, {"comma", "comma"}, {"period", "period"}, {"slash", "slash"},
        {"KP_Enter", "KP_Enter"}, {"KP_enter", "KP_Enter"},
        {"KP_Add", "KP_Add"}, {"KP_Plus", "KP_Add"},
        {"KP_Subtract", "KP_Subtract"}, {"KP_Minus", "KP_Subtract"},
        {"KP_Decimal", "KP_Decimal"}, {"KP_Period", "KP_Decimal"},
        {"KP_0", "KP_0"}, {"KP_1", "KP_1"}, {"KP_2", "KP_2"}, {"KP_3", "KP_3"}, {"KP_4", "KP_4"},
        {"KP_5", "KP_5"}, {"KP_6", "KP_6"}, {"KP_7", "KP_7"}, {"KP_8", "KP_8"}, {"KP_9", "KP_9"},
        {"Multi_key", "Multi_key"}, {"MultiKey", "Multi_key"},
        {"Compose", "Compose"}, {"compose", "Compose"},
        {"Undo", "Undo"}, {"undo", "Undo"}, {"Redo", "Redo"}, {"redo", "Redo"},
        {"Copy", "Copy"}, {"copy", "Copy"}, {"Cut", "Cut"}, {"cut", "Cut"},
        {"Paste", "Paste"}, {"paste", "Paste"}, {"Find", "Find"}, {"find", "Find"},
    };
    return t;
}

QString keyTokenForQtKey(int key)
{
    if (key >= Qt::Key_A && key <= Qt::Key_Z) {
        return QString(QChar(key)).toLower();
    }
    if (key >= 'a' && key <= 'z') {
        return QString(QChar(key));
    }
    if (key >= '0' && key <= '9') {
        return QString(QChar(key));
    }
    if (key >= Qt::Key_F1 && key <= Qt::Key_F12) {
        return QStringLiteral("F%1").arg(key - Qt::Key_F1 + 1);
    }
    switch (key) {
    case Qt::Key_Space: return QStringLiteral("space");
    case Qt::Key_Escape: return QStringLiteral("Escape");
    case Qt::Key_Tab: return QStringLiteral("Tab");
    case Qt::Key_Backspace: return QStringLiteral("BackSpace");
    case Qt::Key_Return: return QStringLiteral("Return");
    case Qt::Key_Enter: return QStringLiteral("KP_Enter");
    case Qt::Key_Insert: return QStringLiteral("Insert");
    case Qt::Key_Delete: return QStringLiteral("Delete");
    case Qt::Key_Pause: return QStringLiteral("Pause");
    case Qt::Key_Print:
    case Qt::Key_SysReq: return QStringLiteral("Print");
    case Qt::Key_Home: return QStringLiteral("Home");
    case Qt::Key_End: return QStringLiteral("End");
    case Qt::Key_Left: return QStringLiteral("Left");
    case Qt::Key_Right: return QStringLiteral("Right");
    case Qt::Key_Up: return QStringLiteral("Up");
    case Qt::Key_Down: return QStringLiteral("Down");
    case Qt::Key_PageUp: return QStringLiteral("Page_Up");
    case Qt::Key_PageDown: return QStringLiteral("Page_Down");
    case Qt::Key_CapsLock: return QStringLiteral("Caps_Lock");
    case Qt::Key_NumLock: return QStringLiteral("Num_Lock");
    case Qt::Key_ScrollLock: return QStringLiteral("Scroll_Lock");
    case Qt::Key_Menu: return QStringLiteral("Menu");
    case Qt::Key_Minus:
    case Qt::Key_Underscore: return QStringLiteral("minus");
    case Qt::Key_Plus: return QStringLiteral("plus");
    case Qt::Key_Equal: return QStringLiteral("equal");
    case Qt::Key_BracketLeft:
    case Qt::Key_BraceLeft: return QStringLiteral("bracketleft");
    case Qt::Key_BracketRight:
    case Qt::Key_BraceRight: return QStringLiteral("bracketright");
    case Qt::Key_Backslash:
    case Qt::Key_Bar: return QStringLiteral("backslash");
    case Qt::Key_Semicolon:
    case Qt::Key_Colon: return QStringLiteral("semicolon");
    case Qt::Key_Apostrophe:
    case Qt::Key_QuoteDbl: return QStringLiteral("apostrophe");
    case Qt::Key_QuoteLeft:
    case Qt::Key_AsciiTilde: return QStringLiteral("grave");
    case Qt::Key_Comma:
    case Qt::Key_Less: return QStringLiteral("comma");
    case Qt::Key_Period:
    case Qt::Key_Greater: return QStringLiteral("period");
    case Qt::Key_Slash:
    case Qt::Key_Question: return QStringLiteral("slash");
    case Qt::Key_Exclam: return QStringLiteral("1");
    case Qt::Key_At: return QStringLiteral("2");
    case Qt::Key_NumberSign: return QStringLiteral("3");
    case Qt::Key_Dollar: return QStringLiteral("4");
    case Qt::Key_Percent: return QStringLiteral("5");
    case Qt::Key_AsciiCircum: return QStringLiteral("6");
    case Qt::Key_Ampersand: return QStringLiteral("7");
    case Qt::Key_Asterisk: return QStringLiteral("8");
    case Qt::Key_ParenLeft: return QStringLiteral("9");
    case Qt::Key_ParenRight: return QStringLiteral("0");
    default: return QString();
    }
}

QString sideModifierName(int key, int nativeVirtualKey, int nativeScanCode)
{
    // X11 keysyms delivered as nativeVirtualKey on XCB.
    switch (nativeVirtualKey) {
    case 0xffe1: return QStringLiteral("Shift_L");
    case 0xffe2: return QStringLiteral("Shift_R");
    case 0xffe3: return QStringLiteral("Control_L");
    case 0xffe4: return QStringLiteral("Control_R");
    case 0xffe9: return QStringLiteral("Alt_L");
    case 0xffea: return QStringLiteral("Alt_R");
    case 0xffeb: return QStringLiteral("Super_L");
    case 0xffec: return QStringLiteral("Super_R");
    case 0xffe7: return QStringLiteral("Super_L");
    case 0xffe8: return QStringLiteral("Super_R");
    default: break;
    }
    // X11 keycodes (evdev + 8) as well as raw evdev codes (Wayland).
    switch (nativeScanCode) {
    case 37: case 29: return QStringLiteral("Control_L");
    case 105: case 97: return QStringLiteral("Control_R");
    case 50: case 42: return QStringLiteral("Shift_L");
    case 62: case 54: return QStringLiteral("Shift_R");
    case 64: case 56: return QStringLiteral("Alt_L");
    case 108: case 100: return QStringLiteral("Alt_R");
    case 133: case 125: return QStringLiteral("Super_L");
    case 134: case 126: return QStringLiteral("Super_R");
    default: break;
    }
    switch (key) {
    case Qt::Key_Shift: return QStringLiteral("Shift_L");
    case Qt::Key_Control: return QStringLiteral("Control_L");
    case Qt::Key_Alt: return QStringLiteral("Alt_L");
    case Qt::Key_Meta: return QStringLiteral("Super_L");
    default: return QString();
    }
}

QString withModifierPrefix(const QString &token, int modifiers, int excludeMask)
{
    const int mods = modifiers & ~excludeMask;
    QStringList parts;
    if (mods & Qt::ShiftModifier) parts << QStringLiteral("shift");
    if (mods & Qt::ControlModifier) parts << QStringLiteral("ctrl");
    if (mods & Qt::AltModifier) parts << QStringLiteral("alt");
    if (mods & Qt::MetaModifier) parts << QStringLiteral("super");
    parts << token;
    return parts.join(QLatin1Char('+'));
}

QString friendlyKey(const QString &token)
{
    static const QHash<QString, QString> friendly = {
        {"space", "Space"}, {"minus", "-"}, {"plus", "+"}, {"equal", "="}, {"bracketleft", "["},
        {"bracketright", "]"}, {"backslash", "\\"}, {"semicolon", ";"}, {"apostrophe", "'"},
        {"grave", "`"}, {"comma", ","}, {"period", "."}, {"slash", "/"},
        {"Page_Up", "Page Up"}, {"Page_Down", "Page Down"},
        {"Control_L", "Left Ctrl"}, {"Control_R", "Right Ctrl"},
        {"Shift_L", "Left Shift"}, {"Shift_R", "Right Shift"},
        {"Alt_L", "Left Alt"}, {"Alt_R", "Right Alt"},
        {"Super_L", "Left Super"}, {"Super_R", "Right Super"},
    };
    return friendly.value(token, token);
}

} // namespace

KeySpec::KeySpec(QObject *parent)
    : QObject(parent)
{
}

QString KeySpec::fromKeyEvent(int key, int modifiers, int nativeVirtualKey, int nativeScanCode) const
{
    if (key <= 0) {
        return QString();
    }
    if (key == Qt::Key_AltGr) {
        return withModifierPrefix(QStringLiteral("Alt_R"), modifiers, Qt::AltModifier);
    }
    if (key == Qt::Key_Super_L || key == Qt::Key_Super_R) {
        const QString token = key == Qt::Key_Super_L ? QStringLiteral("Super_L") : QStringLiteral("Super_R");
        return withModifierPrefix(token, modifiers, Qt::MetaModifier);
    }
    if (key == Qt::Key_Shift || key == Qt::Key_Control || key == Qt::Key_Alt || key == Qt::Key_Meta) {
        const QString token = sideModifierName(key, nativeVirtualKey, nativeScanCode);
        if (token.isEmpty()) {
            return QString();
        }
        int own = 0;
        switch (key) {
        case Qt::Key_Shift: own = Qt::ShiftModifier; break;
        case Qt::Key_Control: own = Qt::ControlModifier; break;
        case Qt::Key_Alt: own = Qt::AltModifier; break;
        case Qt::Key_Meta: own = Qt::MetaModifier; break;
        default: break;
        }
        return withModifierPrefix(token, modifiers, own);
    }

    QString token;
    const bool keypad = (modifiers & Qt::KeypadModifier) != 0;
    if (keypad) {
        if (key >= Qt::Key_0 && key <= Qt::Key_9) {
            token = QStringLiteral("KP_%1").arg(key - Qt::Key_0);
        } else if (key == Qt::Key_Plus) {
            token = QStringLiteral("KP_Add");
        } else if (key == Qt::Key_Minus) {
            token = QStringLiteral("KP_Subtract");
        } else if (key == Qt::Key_Period) {
            token = QStringLiteral("KP_Decimal");
        }
    }
    if (token.isEmpty()) {
        if (key >= Qt::Key_F1 && key <= Qt::Key_F12) {
            token = QStringLiteral("F%1").arg(key - Qt::Key_F1 + 1);
        } else {
            token = keyTokenForQtKey(key);
        }
    }
    if (token.isEmpty()) {
        return QString();
    }
    if (!keypad && (token == QLatin1String("plus") ||
                    (token == QLatin1String("equal") && (modifiers & Qt::ShiftModifier)))) {
        token = QStringLiteral("plus");
    }

    QStringList parts;
    if ((modifiers & Qt::ShiftModifier) && token != QLatin1String("plus")) parts << QStringLiteral("shift");
    if (modifiers & Qt::ControlModifier) parts << QStringLiteral("ctrl");
    if (modifiers & Qt::AltModifier) parts << QStringLiteral("alt");
    if (modifiers & Qt::MetaModifier) parts << QStringLiteral("super");
    parts << token;
    return parts.join(QLatin1Char('+'));
}

QString KeySpec::canonical(const QString &spec, QString *error)
{
    auto fail = [error](const QString &msg) {
        if (error) {
            *error = msg;
        }
        return QString();
    };
    if (spec.isEmpty()) {
        return fail(QStringLiteral("empty key spec"));
    }
    const QStringList parts = spec.split(QLatin1Char('+'));
    if (parts.isEmpty() || parts.last().isEmpty()) {
        return fail(QStringLiteral("empty key in spec: %1").arg(spec));
    }
    QStringList modTokens = parts;
    const QString last = modTokens.takeLast();
    bool shift = false, ctrl = false, alt = false, super = false, lock = false;
    for (const QString &raw : modTokens) {
        const QString t = raw.toLower();
        if (t.isEmpty()) {
            continue;
        }
        if (t == QLatin1String("shift")) shift = true;
        else if (t == QLatin1String("ctrl") || t == QLatin1String("control")) ctrl = true;
        else if (t == QLatin1String("alt")) alt = true;
        else if (t == QLatin1String("super") || t == QLatin1String("meta")) super = true;
        else if (t == QLatin1String("lock") || t == QLatin1String("capslock")) lock = true;
        else return fail(QStringLiteral("unknown modifier: %1").arg(t));
    }

    QString key;
    const auto it = namedKeyTable().constFind(last);
    if (it != namedKeyTable().constEnd()) {
        key = it.value();
    } else if (last.size() == 1) {
        const QChar c = last.at(0);
        if (c.isLetter() && c.isUpper()) {
            return fail(QStringLiteral("use lower-case character keys with shift modifier: %1").arg(spec));
        }
        key = QString(c);
    } else {
        return fail(QStringLiteral("unknown key in spec: %1").arg(spec));
    }

    if (key == QLatin1String("equal") && shift) {
        key = QStringLiteral("plus");
        shift = false;
    }
    QStringList out;
    if (shift) out << QStringLiteral("shift");
    if (ctrl) out << QStringLiteral("ctrl");
    if (alt) out << QStringLiteral("alt");
    if (super) out << QStringLiteral("super");
    if (lock) out << QStringLiteral("lock");
    out << key;
    return out.join(QLatin1Char('+'));
}

QVariantMap KeySpec::validate(const QString &spec) const
{
    QString error;
    const QString canon = canonical(spec, &error);
    if (canon.isEmpty()) {
        return {{QStringLiteral("ok"), false},
                {QStringLiteral("message"), QStringLiteral("按键格式无效：%1").arg(error)}};
    }
    return {{QStringLiteral("ok"), true},
            {QStringLiteral("canonical"), canon},
            {QStringLiteral("display"), displayName(canon)}};
}

QString KeySpec::displayName(const QString &spec) const
{
    const QString canon = canonical(spec);
    if (canon.isEmpty()) {
        return spec;
    }
    QStringList out;
    const QStringList parts = canon.split(QLatin1Char('+'));
    for (int i = 0; i < parts.size(); ++i) {
        const QString &p = parts.at(i);
        const bool lastPart = (i == parts.size() - 1);
        if (!lastPart) {
            if (p == QLatin1String("ctrl")) out << QStringLiteral("Ctrl");
            else if (p == QLatin1String("shift")) out << QStringLiteral("Shift");
            else if (p == QLatin1String("alt")) out << QStringLiteral("Alt");
            else if (p == QLatin1String("super")) out << QStringLiteral("Super");
            else if (p == QLatin1String("lock")) out << QStringLiteral("CapsLock");
            else out << p;
        } else {
            out << friendlyKey(p);
        }
    }
    return out.join(QStringLiteral(" + "));
}

QStringList KeySpec::voiceHoldCandidates() const
{
    return {QStringLiteral("Control_R"), QStringLiteral("Alt_R"), QStringLiteral("Shift_R"),
            QStringLiteral("Pause"), QStringLiteral("Scroll_Lock"), QStringLiteral("F9"),
            QStringLiteral("F10"), QStringLiteral("F11"), QStringLiteral("F12")};
}

QStringList KeySpec::namedKeys() const
{
    static const QStringList names = {
        "BackSpace", "Tab", "Return", "Escape", "Delete", "Insert", "Home", "End",
        "Page_Up", "Page_Down", "Left", "Right", "Up", "Down", "space",
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
        "Alt_L", "Alt_R", "Control_L", "Control_R", "Shift_L", "Shift_R",
        "Super_L", "Super_R", "Pause", "Scroll_Lock", "Num_Lock", "Caps_Lock", "Menu", "Print",
        "minus", "plus", "equal", "bracketleft", "bracketright", "backslash", "semicolon",
        "apostrophe", "grave", "comma", "period", "slash",
        "KP_Enter", "KP_Add", "KP_Subtract", "KP_Decimal",
        "KP_0", "KP_1", "KP_2", "KP_3", "KP_4", "KP_5", "KP_6", "KP_7", "KP_8", "KP_9",
        "Multi_key", "Compose", "Undo", "Redo", "Copy", "Cut", "Paste", "Find",
    };
    return names;
}
