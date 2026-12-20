import QtQuick

// CyIME 主题令牌。默认值等价于 data/themes/aurora.json，
// 具体主题由宿主（fcitx5-cyime-ui）读取 JSON 后调用 applyTheme() 注入。
QtObject {
    id: theme
    objectName: "cyimeTheme"

    property string themeId: "aurora"
    property string themeName: "Aurora"
    property bool dark: true

    property color bg: "#12161F"
    property color fg: "#E6EDF7"
    property color border: "#2B3546"
    property color accent: "#5EC8F2"
    property color accentFg: "#06131C"
    property color candidateBg: "#1A2130"
    property color candidateFg: "#D6E0EE"
    property color highlightBg: "#274A63"
    property color highlightFg: "#FFFFFF"
    property color commentFg: "#8A97AB"
    property color preeditFg: "#9FD8F5"
    property color panelShadow: "#99000000"
    property color error: "#FF6B7A"

    property int radiusPanel: 14
    property int radiusCandidate: 8

    property int panelPadding: 10
    property int candidateGap: 6
    property int fontSize: 15
    property int candidateFontSize: 15

    property string fontFamily: "Noto Sans CJK SC"
    property var fontFallback: ["Source Han Sans SC", "Microsoft YaHei", "WenQuanYi Micro Hei", "sans-serif"]

    property real opacity: 0.96
    property int shadowBlur: 24
    property int shadowOffsetY: 6
    property color shadowColor: "#80000000"

    // 面板底色已叠加 opacity；阴影色保留 alpha。
    readonly property color panelBg: Qt.rgba(bg.r, bg.g, bg.b, opacity)
    readonly property color shadowBg: Qt.rgba(shadowColor.r, shadowColor.g, shadowColor.b, shadowColor.a)

    function clamp(value, low, high) {
        return Math.max(low, Math.min(high, value));
    }

    function parseColor(value, fallback) {
        if (typeof value !== "string")
            return fallback;
        var s = value.trim();
        if (s.charAt(0) !== "#")
            return fallback;
        var hex = s.substring(1);
        if (hex.length === 6 && /^[0-9a-fA-F]{6}$/.test(hex)) {
            return Qt.rgba(parseInt(hex.substring(0, 2), 16) / 255,
                           parseInt(hex.substring(2, 4), 16) / 255,
                           parseInt(hex.substring(4, 6), 16) / 255,
                           1.0);
        }
        if (hex.length === 8 && /^[0-9a-fA-F]{8}$/.test(hex)) {
            // 主题 schema 使用 #AARRGGBB。
            return Qt.rgba(parseInt(hex.substring(2, 4), 16) / 255,
                           parseInt(hex.substring(4, 6), 16) / 255,
                           parseInt(hex.substring(6, 8), 16) / 255,
                           parseInt(hex.substring(0, 2), 16) / 255);
        }
        return fallback;
    }

    function applyColor(group, key, fallback) {
        if (group && typeof group === "object" && group[key] !== undefined)
            return parseColor(group[key], fallback);
        return fallback;
    }

    function numberOr(value, fallback, min, max) {
        if (typeof value !== "number" || !isFinite(value))
            return fallback;
        if (min !== undefined && value < min)
            return min;
        if (max !== undefined && value > max)
            return max;
        return value;
    }

    function intOr(value, fallback, min, max) {
        var n = numberOr(value, fallback, min, max);
        return Math.round(n);
    }

    function applyTheme(data) {
        if (!data || typeof data !== "object")
            return false;

        if (typeof data.id === "string" && data.id.length > 0)
            themeId = data.id;
        if (typeof data.name === "string")
            themeName = data.name;
        if (typeof data.dark === "boolean")
            dark = data.dark;

        var c = data.colors;
        if (c && typeof c === "object") {
            bg = applyColor(c, "bg", bg);
            fg = applyColor(c, "fg", fg);
            border = applyColor(c, "border", border);
            accent = applyColor(c, "accent", accent);
            accentFg = applyColor(c, "accent_fg", accentFg);
            candidateBg = applyColor(c, "candidate_bg", candidateBg);
            candidateFg = applyColor(c, "candidate_fg", candidateFg);
            highlightBg = applyColor(c, "highlight_bg", highlightBg);
            highlightFg = applyColor(c, "highlight_fg", highlightFg);
            commentFg = applyColor(c, "comment_fg", commentFg);
            preeditFg = applyColor(c, "preedit_fg", preeditFg);
            panelShadow = applyColor(c, "panel_shadow", panelShadow);
            error = applyColor(c, "error", error);
        }

        var r = data.radius;
        if (r && typeof r === "object") {
            radiusPanel = intOr(r.panel, radiusPanel, 0, 64);
            radiusCandidate = intOr(r.candidate, radiusCandidate, 0, 64);
        }

        var m = data.metrics;
        if (m && typeof m === "object") {
            panelPadding = intOr(m.panel_padding, panelPadding, 0, 64);
            candidateGap = intOr(m.candidate_gap, candidateGap, 0, 64);
            fontSize = intOr(m.font_size, fontSize, 8, 72);
            candidateFontSize = intOr(m.candidate_font_size, candidateFontSize, 8, 72);
        }

        var f = data.fonts;
        if (f && typeof f === "object") {
            if (typeof f.family === "string" && f.family.length > 0)
                fontFamily = f.family;
            if (Array.isArray(f.fallback))
                fontFallback = f.fallback.slice();
        }

        if (data.opacity !== undefined)
            opacity = numberOr(data.opacity, opacity, 0.0, 1.0);

        var s = data.shadow;
        if (s && typeof s === "object") {
            shadowBlur = intOr(s.blur, shadowBlur, 0, 128);
            shadowOffsetY = intOr(s.offset_y, shadowOffsetY, -64, 64);
            shadowColor = applyColor(s, "color", shadowColor);
        }
        return true;
    }

    // 可选的主题文件加载入口。宿主默认在 C++ 侧读 JSON；该函数供独立 QML 预览使用，
    // file:// 需要 QML_XHR_ALLOW_FILE_READ=1，qrc:/ 资源可直接读取。
    function loadThemeFromUrl(url, onDone) {
        var xhr = new XMLHttpRequest();
        xhr.onreadystatechange = function () {
            if (xhr.readyState !== XMLHttpRequest.DONE)
                return;
            var ok = xhr.status === 0 || (xhr.status >= 200 && xhr.status < 300);
            var parsed = null;
            if (ok) {
                try {
                    parsed = JSON.parse(xhr.responseText);
                } catch (e) {
                    parsed = null;
                }
            }
            var applied = parsed !== null && applyTheme(parsed);
            if (typeof onDone === "function")
                onDone(applied);
        };
        try {
            xhr.open("GET", url, true);
            xhr.send();
        } catch (e) {
            if (typeof onDone === "function")
                onDone(false);
        }
    }
}
