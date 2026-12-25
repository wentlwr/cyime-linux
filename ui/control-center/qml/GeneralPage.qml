import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    readonly property var fields: settingsBridge.fields
    property var schemaEntries: []
    property bool schemaLoaded: false

    readonly property var themeEntries: {
        var list = themeBridge.themes
        var out = []
        for (var i = 0; i < list.length; i++) {
            var t = list[i]
            out.push({ id: t.id, label: t.name && t.name.length > 0 ? t.name : t.id })
        }
        return out
    }

    readonly property var punctuationEntries: [
        { id: "follow_mode", label: "跟随方案 (follow_mode)" },
        { id: "full_width", label: "全角标点 (full_width)" },
        { id: "ascii", label: "半角 ASCII 标点 (ascii)" }
    ]

    function reloadSchemas() {
        var r = settingsBridge.listSchemas()
        if (r && r.ok) {
            var list = r.schemas ? Array.from(r.schemas) : []
            var entries = []
            for (var i = 0; i < list.length; i++) {
                var s = list[i]
                var label = s.name && s.name.length > 0 ? (s.name + " (" + s.id + ")") : String(s.id)
                entries.push({ id: String(s.id), label: label })
            }
            page.schemaEntries = entries
            page.schemaLoaded = true
            feedback.success("输入方案列表已更新：" + entries.length + " 个，当前 " + (r.active || page.fields["schema"] || ""))
        } else {
            feedback.fail("读取输入方案失败：" + (r && r.message ? r.message : "未知错误"))
        }
    }

    function schemaIndex() {
        var active = page.fields["schema"] || ""
        for (var i = 0; i < page.schemaEntries.length; i++) {
            if (page.schemaEntries[i].id === active) {
                return i
            }
        }
        return 0
    }

    function applySchema() {
        if (page.schemaEntries.length === 0) {
            feedback.fail("没有可用的输入方案；请先刷新方案列表")
            return
        }
        var entry = page.schemaEntries[schemaCombo.currentIndex]
        if (!entry) {
            feedback.fail("请选择一个输入方案")
            return
        }
        feedback.fromResult(settingsBridge.setSchema(entry.id))
    }

    function themeIndex() {
        var want = page.fields["appearance.theme"]
        for (var i = 0; i < page.themeEntries.length; i++) {
            if (page.themeEntries[i].id === want) {
                return i
            }
        }
        return 0
    }

    function punctuationIndex() {
        var want = page.fields["punctuation.mode"] || "follow_mode"
        for (var i = 0; i < page.punctuationEntries.length; i++) {
            if (page.punctuationEntries[i].id === want) {
                return i
            }
        }
        return 0
    }

    Component.onCompleted: {
        page.reloadSchemas()
    }

    ColumnLayout {
        id: content
        x: 18
        y: 18
        width: Math.max(200, page.availableWidth - 36)
        spacing: 14

        FeedbackBar {
            id: feedback
        }

        SettingsCard {
            title: "输入方案"
            subtitle: "Config.schema —— Rime 输入方案（通过 list_schemas / set_schema 控制面请求切换）"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "当前方案"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                }
                ThemedComboBox {
                    id: schemaCombo
                    Layout.fillWidth: true
                    Layout.maximumWidth: 360
                    textRole: "label"
                    model: page.schemaEntries.length > 0
                           ? page.schemaEntries
                           : [{ id: String(page.fields["schema"] || ""), label: String(page.fields["schema"] || "（尚未读取方案列表）") }]
                    onActivated: function(index) {
                        var entry = page.schemaEntries[index]
                        if (entry) {
                            schemaCombo.currentIndex = index
                            feedback.fromResult(settingsBridge.setSchema(entry.id))
                        }
                    }
                }
                Binding {
                    target: schemaCombo
                    property: "currentIndex"
                    value: page.schemaIndex()
                }
                Button {
                    text: "刷新方案列表"
                    onClicked: page.reloadSchemas()
                }
            }
            Label {
                Layout.fillWidth: true
                text: "配置中的方案 ID：" + String(page.fields["schema"] || "（未设置）")
                color: themeBridge.subtext
                font.pixelSize: 11
            }
        }

        SettingsCard {
            title: "界面与输入习惯"
            subtitle: "修改后进入配置草稿，点击右上角“应用配置”保存"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "控制中心界面"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                Switch {
                    id: darkModeSwitch
                    text: "深色模式"
                    onClicked: {
                        settingsBridge.set("appearance.dark_mode", checked)
                        feedback.success(checked ? "已切换到深色模式（点击“应用配置”保存）" : "已切换到浅色模式（点击“应用配置”保存）")
                    }
                }
                Binding {
                    target: darkModeSwitch
                    property: "checked"
                    value: page.fields["appearance.dark_mode"] === true
                }
                Label {
                    Layout.fillWidth: true
                    text: darkModeSwitch.checked ? "当前：深色界面" : "当前：浅色界面（默认）"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }
            Label {
                Layout.fillWidth: true
                text: "深色模式只影响控制中心界面配色；候选窗口主题由下方“候选窗口主题”单独控制。"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "候选窗口主题"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                ThemedComboBox {
                    id: themeCombo
                    Layout.fillWidth: true
                    Layout.maximumWidth: 320
                    textRole: "label"
                    model: page.themeEntries
                    onActivated: function(index) {
                        var entry = page.themeEntries[index]
                        if (!entry) {
                            return
                        }
                        themeCombo.currentIndex = index
                        settingsBridge.set("appearance.theme", entry.id)
                        themeBridge.setActiveTheme(entry.id)
                        feedback.success("候选窗口主题已设为 " + entry.label + "（点击“应用配置”保存到守护进程）")
                    }
                }
                Binding {
                    target: themeCombo
                    property: "currentIndex"
                    value: page.themeIndex()
                }
                Label {
                    text: "主题目录共 " + themeBridge.themes.length + " 个主题"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "输出语言"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                ThemedComboBox {
                    id: languageCombo
                    Layout.preferredWidth: 320
                    model: ["简体中文", "繁体中文"]
                    onActivated: function(index) {
                        languageCombo.currentIndex = index
                        var simplified = index === 0
                        settingsBridge.set("simplified_chinese", simplified)
                        feedback.success(simplified ? "已设置为简体中文输出" : "已设置为繁体中文输出")
                    }
                }
                Binding {
                    target: languageCombo
                    property: "currentIndex"
                    value: page.fields["simplified_chinese"] === true ? 0 : 1
                }
                Label {
                    text: "Config.simplified_chinese"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            CheckBox {
                id: fullWidthCheck
                text: "默认全角模式（全角 / 半角）"
                onClicked: {
                    settingsBridge.set("full_width", checked)
                    feedback.success(checked ? "已开启全角模式" : "已关闭全角模式")
                }
            }
            Binding {
                target: fullWidthCheck
                property: "checked"
                value: page.fields["full_width"] === true
            }

            CheckBox {
                id: emojiCheck
                text: "符号输入包含表情（emoji_enabled）"
                onClicked: {
                    settingsBridge.set("emoji_enabled", checked)
                    feedback.success(checked ? "符号输入将包含 Emoji 表情分类" : "符号输入仅显示标点、数学、希腊字母等符号")
                }
            }
            Label {
                Layout.fillWidth: true
                text: "启用后，在符号输入中显示 Emoji 表情分类（Config.emoji_enabled）；关闭后仅显示标点、数学、希腊字母等符号。"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
            Binding {
                target: emojiCheck
                property: "checked"
                value: page.fields["emoji_enabled"] === true
            }

            CheckBox {
                id: asciiCheck
                text: "默认 ASCII 直通模式"
                onClicked: {
                    settingsBridge.set("ascii_mode", checked)
                    feedback.success(checked ? "已开启默认 ASCII 直通" : "已关闭默认 ASCII 直通")
                }
            }
            Binding {
                target: asciiCheck
                property: "checked"
                value: page.fields["ascii_mode"] === true
            }

            Label {
                Layout.fillWidth: true
                text: "状态栏图标显示由 Fcitx5 面板 / 桌面环境托盘控制，守护进程配置中没有对应字段。"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: "恢复内置默认配置（草稿）"
                    onClicked: {
                        if (!settingsBridge.resetDefault()) {
                            feedback.fail(settingsBridge.lastError)
                            return
                        }
                        feedback.success("已恢复内置默认配置草稿；确认无误后点击右上角“应用配置”写入守护进程。")
                    }
                }
                Label {
                    Layout.fillWidth: true
                    text: "resetDefault() 仅重置当前草稿，不会自动保存。"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }
        }

        SettingsCard {
            title: "候选栏与标点"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "每页候选数"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                SpinBox {
                    id: pageSizeSpin
                    from: 3
                    to: 6
                    editable: false
                    onValueModified: {
                        settingsBridge.set("page_size", pageSizeSpin.value)
                        settingsBridge.set("candidate.page_size", pageSizeSpin.value)
                        feedback.success("每页候选数已设为 " + pageSizeSpin.value)
                    }
                }
                Binding {
                    target: pageSizeSpin
                    property: "value"
                    value: Number(page.fields["page_size"] || 6)
                }
                Label {
                    text: "Config.page_size（同步 candidate.page_size）"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "声调键"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                Label {
                    text: "7 = 一声，8 = 二声，9 = 三声，0 = 四声（拼音输入时作用于当前音节）"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "标点模式"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                ThemedComboBox {
                    id: punctuationCombo
                    Layout.preferredWidth: 320
                    textRole: "label"
                    model: page.punctuationEntries
                    onActivated: function(index) {
                        var entry = page.punctuationEntries[index]
                        if (!entry) {
                            return
                        }
                        punctuationCombo.currentIndex = index
                        settingsBridge.set("punctuation.mode", entry.id)
                        feedback.success("标点模式已设为 " + entry.label)
                    }
                }
                Binding {
                    target: punctuationCombo
                    property: "currentIndex"
                    value: page.punctuationIndex()
                }
            }

            CheckBox {
                id: inlinePreeditCheck
                text: "行内预编辑（inline_preedit）"
                onClicked: {
                    settingsBridge.set("inline_preedit", checked)
                    feedback.success(checked ? "已开启行内预编辑" : "已关闭行内预编辑")
                }
            }
            Binding {
                target: inlinePreeditCheck
                property: "checked"
                value: page.fields["inline_preedit"] === true
            }

            CheckBox {
                id: showCodeCheck
                text: "候选栏显示输入编码（show_code_in_bar）"
                onClicked: {
                    settingsBridge.set("show_code_in_bar", checked)
                    feedback.success(checked ? "已开启编码显示" : "已关闭编码显示")
                }
            }
            Binding {
                target: showCodeCheck
                property: "checked"
                value: page.fields["show_code_in_bar"] === true
            }

            CheckBox {
                id: showCommentCheck
                text: "显示候选注释（candidate.show_comment）"
                onClicked: {
                    settingsBridge.set("candidate.show_comment", checked)
                    feedback.success(checked ? "已显示候选注释" : "已隐藏候选注释")
                }
            }
            Binding {
                target: showCommentCheck
                property: "checked"
                value: page.fields["candidate.show_comment"] !== false
            }
        }
    }
}
