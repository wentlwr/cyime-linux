import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    readonly property var fields: settingsBridge.fields

    readonly property var listFields: [
        { path: "keymap.previous_page", title: "上一页候选", hint: "默认：-（横排数字区减号 / minus）、Up、Page_Up" },
        { path: "keymap.next_page", title: "下一页候选", hint: "默认：=（横排数字区等号 / equal）、+（plus）、Down、Page_Down" },
        { path: "keymap.select_candidate", title: "选择候选", hint: "默认：数字键 1-6，对应当前页第 1-6 个候选；声调键 7=一声 8=二声 9=三声 0=四声" },
        { path: "keymap.forget_candidate", title: "忘记候选 / 降低词频", hint: "默认：shift+Delete" },
        { path: "keymap.toggle_sentence_editor", title: "切换连句编辑", hint: "默认：ctrl+Return" },
        { path: "keymap.toggle_symbol_panel", title: "打开/关闭符号与表情面板", hint: "默认：ctrl+grave（Ctrl + 数字行左侧的 ` 键）" },
        { path: "keymap.passthrough", title: "透传按键（直接交给应用）", hint: "默认：空" }
    ]

    readonly property var voiceTriggerCandidates: keySpec.voiceHoldCandidates()

    function listOf(path) {
        var v = page.fields[path]
        if (v !== undefined && v !== null && typeof v.length === "number" && typeof v !== "string") {
            return Array.from(v)
        }
        if (v === undefined || v === null || String(v).length === 0) {
            return []
        }
        return [String(v)]
    }

    function addKey(path, spec) {
        var check = keySpec.validate(spec)
        if (!check.ok) {
            feedback.fail("按键格式无效：" + (check.message || spec))
            return
        }
        var canon = check.canonical
        var arr = page.listOf(path)
        var out = []
        for (var i = 0; i < arr.length; i++) {
            if (String(arr[i]) !== canon) {
                out.push(String(arr[i]))
            }
        }
        out.push(canon)
        settingsBridge.set(path, out)
        feedback.success("已添加按键 " + canon + " 到 " + path + "（草稿）")
    }

    function removeKey(path, index) {
        var arr = page.listOf(path)
        var out = []
        for (var i = 0; i < arr.length; i++) {
            if (i !== index) {
                out.push(String(arr[i]))
            }
        }
        settingsBridge.set(path, out)
        feedback.success("已从 " + path + " 移除按键 " + String(arr[index] || "") + "（草稿）")
    }

    function restoreDefaults(kind) {
        if (kind === "page") {
            settingsBridge.set("keymap.previous_page", ["minus", "Up", "Page_Up"])
            settingsBridge.set("keymap.next_page", ["equal", "plus", "Down", "Page_Down"])
            feedback.success("已恢复翻页键默认值")
        } else if (kind === "select") {
            settingsBridge.set("keymap.select_candidate", ["1", "2", "3", "4", "5", "6"])
            feedback.success("已恢复候选选择键默认值")
        } else if (kind === "misc") {
            settingsBridge.set("keymap.forget_candidate", ["shift+Delete"])
            settingsBridge.set("keymap.toggle_sentence_editor", ["ctrl+Return"])
            settingsBridge.set("keymap.toggle_symbol_panel", ["ctrl+grave"])
            feedback.success("已恢复忘记候选 / 连句编辑 / 符号面板默认值")
        }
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
            title: "语音按键"
            subtitle: "Config.keymap.voice_trigger / voice_trigger_mode —— 快捷键语法与 cyime-core 的 parse_key_spec 一致（如 ctrl+space、RightAlt、F12）"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "触发方式"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                ComboBox {
                    id: triggerModeCombo
                    Layout.preferredWidth: 280
                    model: [
                        { id: "hold", label: "按住说话 (hold)" },
                        { id: "toggle", label: "按一下开始 / 结束 (toggle)" }
                    ]
                    textRole: "label"
                    onActivated: function(index) {
                        triggerModeCombo.currentIndex = index
                        var mode = index === 0 ? "hold" : "toggle"
                        settingsBridge.set("keymap.voice_trigger_mode", mode)
                        feedback.success("语音触发方式已设为 " + mode)
                    }
                }
                Binding {
                    target: triggerModeCombo
                    property: "currentIndex"
                    value: page.fields["keymap.voice_trigger_mode"] === "toggle" ? 1 : 0
                }
            }

            Label {
                text: "按住说话键（voice_trigger）"
                color: themeBridge.textColor
                font.pixelSize: 13
            }
            KeyCapture {
                captureModel: keySpec
                targetPath: "keymap.voice_trigger"
                currentSpec: String(page.fields["keymap.voice_trigger"] || "")
                onSpecEdited: function(path, spec) {
                    if (spec.length === 0) {
                        settingsBridge.set(path, null)
                        feedback.success("已清除语音快捷键")
                        return
                    }
                    var check = keySpec.validate(spec)
                    if (!check.ok) {
                        feedback.fail("按键格式无效：" + (check.message || spec))
                        return
                    }
                    settingsBridge.set(path, check.canonical)
                    feedback.success("语音快捷键已设为 " + check.canonical + "（草稿）")
                }
            }
            Label {
                Layout.fillWidth: true
                text: "推荐按键（来自协议 named key 列表）：" + page.voiceTriggerCandidates.join("、")
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: "当前值：" + String(page.fields["keymap.voice_trigger"] || "（未设置，使用语音面板的默认触发键）")
                color: themeBridge.subtext
                font.pixelSize: 11
                elide: Text.ElideRight
            }
        }

        Repeater {
            model: page.listFields

            delegate: SettingsCard {
                id: fieldCard
                readonly property var field: modelData
                title: field.title
                subtitle: "Config." + field.path + "　·　" + field.hint

                Flow {
                    Layout.fillWidth: true
                    spacing: 8

                    Repeater {
                        model: page.listOf(fieldCard.field.path)

                        delegate: Rectangle {
                            implicitHeight: 30
                            implicitWidth: keyLabel.implicitWidth + removeButton.implicitWidth + 26
                            radius: 6
                            color: themeBridge.selectedBg
                            border.width: 1
                            border.color: themeBridge.border

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 4
                                spacing: 4
                                Label {
                                    id: keyLabel
                                    text: keySpec.displayName(String(modelData))
                                    color: themeBridge.selectedText
                                    font.pixelSize: 12
                                    font.family: "monospace"
                                }
                                Button {
                                    id: removeButton
                                    flat: true
                                    text: "移除"
                                    font.pixelSize: 11
                                    implicitHeight: 24
                                    implicitWidth: 46
                                    onClicked: page.removeKey(fieldCard.field.path, index)
                                }
                            }
                        }
                    }

                    Label {
                        visible: page.listOf(fieldCard.field.path).length === 0
                        text: "（当前没有绑定按键）"
                        color: themeBridge.subtext
                        font.pixelSize: 12
                    }
                }

                KeyCapture {
                    captureModel: keySpec
                    targetPath: fieldCard.field.path
                    currentSpec: ""
                    allowClear: false
                    displayOverride: "点击后按下按键以添加到“" + fieldCard.field.title + "”"
                    onSpecEdited: function(path, spec) {
                        if (spec.length > 0) {
                            page.addKey(path, spec)
                        }
                    }
                }
            }
        }

        SettingsCard {
            title: "恢复默认"
            subtitle: "仅修改配置草稿，点击右上角“应用配置”才会写入守护进程"

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Button {
                    text: "恢复翻页键默认"
                    onClicked: page.restoreDefaults("page")
                }
                Button {
                    text: "恢复候选选择键默认"
                    onClicked: page.restoreDefaults("select")
                }
                Button {
                    text: "恢复其他默认"
                    onClicked: page.restoreDefaults("misc")
                }
            }
        }

        SettingsCard {
            title: "快捷键语法"
            subtitle: "修饰键：ctrl / alt / shift / super，可组合；命名键如 Up、Page_Down、Return、space、F1…；多数按键需小写，带 shift 的字母键请写成 shift+字母"

            Label {
                Layout.fillWidth: true
                text: "示例：ctrl+space　RightAlt　shift+Delete　ctrl+Return　F12"
                color: themeBridge.subtext
                font.pixelSize: 12
                font.family: "monospace"
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: "当前已知命名键：" + keySpec.namedKeys().join("、")
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }
    }
}
