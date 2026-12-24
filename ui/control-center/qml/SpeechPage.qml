import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    readonly property var fields: settingsBridge.fields
    property var modelRows: []
    property bool modelsLoaded: false
    property bool modelsLoading: false
    property int modelsSeq: 0

    function refreshModels() {
        if (page.modelsLoading) {
            return
        }
        page.modelsLoading = true
        page.modelRows = []
        page.modelsSeq += 1
        daemon.runCliAsync("speech-models-" + page.modelsSeq, ["models", "list"], 15000)
    }

    Connections {
        target: daemon

        function onCliFinished(requestId, exitCode, output, result) {
            if (requestId.indexOf("speech-models-") !== 0) {
                return
            }
            var r = result
            page.modelsLoading = false
            page.modelsLoaded = true
            if (r && r.ok) {
                var list = r.data
                if (list !== undefined && list !== null && typeof list.length === "number" && typeof list !== "string") {
                    list = Array.from(list)
                    page.modelRows = list
                    feedback.success("模型列表已刷新，共 " + list.length + " 个条目")
                } else {
                    page.modelRows = []
                    feedback.fail("模型列表返回了非数组结果：" + JSON.stringify(list))
                }
            } else {
                feedback.fail("读取模型列表失败：" + (r && r.message ? r.message : "未知错误"))
            }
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
            title: "语音输入 / 听写"
            subtitle: "Config.speech —— 按住说话键在“快捷键”页设置（keymap.voice_trigger / voice_trigger_mode）"

            CheckBox {
                id: speechEnabledCheck
                text: "启用语音输入"
                onClicked: {
                    settingsBridge.set("speech.enabled", checked)
                    feedback.success(checked ? "已启用语音输入" : "已关闭语音输入")
                }
            }
            Binding {
                target: speechEnabledCheck
                property: "checked"
                value: page.fields["speech.enabled"] === true
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "识别引擎"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                TextField {
                    id: engineField
                    Layout.fillWidth: true
                    Layout.maximumWidth: 360
                    placeholderText: "sherpa-onnx-sensevoice"
                    onEditingFinished: {
                        settingsBridge.set("speech.engine", engineField.text)
                        feedback.success("识别引擎已设为 " + (engineField.text.length > 0 ? engineField.text : "（空）"))
                    }
                }
                Binding {
                    target: engineField
                    property: "text"
                    value: String(page.fields["speech.engine"] || "")
                }
                Label {
                    text: "speech.engine"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "转写语言"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                TextField {
                    id: languageField
                    Layout.preferredWidth: 160
                    placeholderText: "zh"
                    onEditingFinished: {
                        settingsBridge.set("speech.language", languageField.text)
                        feedback.success("转写语言已设为 " + (languageField.text.length > 0 ? languageField.text : "（空）"))
                    }
                }
                Binding {
                    target: languageField
                    property: "text"
                    value: String(page.fields["speech.language"] || "")
                }
                Label {
                    text: "触发方式：" + String(page.fields["keymap.voice_trigger_mode"] || "hold")
                          + "　·　当前快捷键：" + String(page.fields["keymap.voice_trigger"] || "（未设置）")
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "转写模型目录"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                TextField {
                    id: modelDirField
                    Layout.fillWidth: true
                    Layout.maximumWidth: 420
                    placeholderText: "留空 = 自动选择内置或已安装语音模型"
                    onEditingFinished: {
                        settingsBridge.set("speech.model_dir", modelDirField.text)
                        feedback.success("语音模型目录已更新")
                    }
                }
                Binding {
                    target: modelDirField
                    property: "text"
                    value: String(page.fields["speech.model_dir"] || "")
                }
            }
            Label {
                Layout.fillWidth: true
                text: "留空时自动使用随输入法安装包内置的 Vinput X-ASR 语音模型；在“模型”页安装并切换其他语音模型后会自动写入目录并热生效。"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }

        SettingsCard {
            title: "采集与识别参数"
            subtitle: "Config.speech 的采样、VAD、标点与流式结果选项"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "采样率 (Hz)"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                SpinBox {
                    id: sampleRateSpin
                    from: 8000
                    to: 48000
                    stepSize: 1000
                    editable: true
                    onValueModified: {
                        settingsBridge.set("speech.sample_rate", sampleRateSpin.value)
                        feedback.success("采样率已设为 " + sampleRateSpin.value + " Hz（草稿）")
                    }
                }
                Binding {
                    target: sampleRateSpin
                    property: "value"
                    value: Number(page.fields["speech.sample_rate"] || 16000)
                }
                Label {
                    text: "声道数"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                }
                SpinBox {
                    id: channelsSpin
                    from: 1
                    to: 2
                    editable: false
                    onValueModified: {
                        settingsBridge.set("speech.channels", channelsSpin.value)
                        feedback.success("声道数已设为 " + channelsSpin.value + "（草稿）")
                    }
                }
                Binding {
                    target: channelsSpin
                    property: "value"
                    value: Number(page.fields["speech.channels"] || 1)
                }
                Label {
                    text: "最长时长 (秒)"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                }
                SpinBox {
                    id: maxSecondsSpin
                    from: 5
                    to: 300
                    stepSize: 5
                    editable: true
                    onValueModified: {
                        settingsBridge.set("speech.max_seconds", maxSecondsSpin.value)
                        feedback.success("最长录音时长已设为 " + maxSecondsSpin.value + " 秒（草稿）")
                    }
                }
                Binding {
                    target: maxSecondsSpin
                    property: "value"
                    value: Number(page.fields["speech.max_seconds"] || 60)
                }
            }

            CheckBox {
                id: vadCheck
                text: "启用语音活动检测（VAD）"
                onClicked: {
                    settingsBridge.set("speech.vad", checked)
                    feedback.success(checked ? "已启用 VAD" : "已关闭 VAD")
                }
            }
            Binding {
                target: vadCheck
                property: "checked"
                value: page.fields["speech.vad"] !== false
            }

            CheckBox {
                id: punctuationCheck
                text: "自动添加标点"
                onClicked: {
                    settingsBridge.set("speech.punctuation", checked)
                    feedback.success(checked ? "已启用自动标点" : "已关闭自动标点")
                }
            }
            Binding {
                target: punctuationCheck
                property: "checked"
                value: page.fields["speech.punctuation"] !== false
            }

            CheckBox {
                id: partialCheck
                text: "显示中间识别结果（partial_results）"
                onClicked: {
                    settingsBridge.set("speech.partial_results", checked)
                    feedback.success(checked ? "已开启中间结果" : "已关闭中间结果")
                }
            }
            Binding {
                target: partialCheck
                property: "checked"
                value: page.fields["speech.partial_results"] !== false
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "触发协议标识"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 140
                }
                TextField {
                    id: triggerField
                    Layout.preferredWidth: 240
                    placeholderText: "hold_to_talk"
                    onEditingFinished: {
                        settingsBridge.set("speech.trigger", triggerField.text)
                        feedback.success("触发标识已设为 " + triggerField.text)
                    }
                }
                Binding {
                    target: triggerField
                    property: "text"
                    value: String(page.fields["speech.trigger"] || "")
                }
                Label {
                    text: "Config.speech.trigger"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }
        }

        SettingsCard {
            title: "按住说话阈值与调优存储"
            subtitle: "crates/cyime-media-speech/src/speech_tuning.rs —— 调优 JSON 不在守护进程 Config 内，由语音模块直接读写"

            Label {
                Layout.fillWidth: true
                text: "默认按住阈值：1000 ms（hold_threshold_ms）　·　默认收尾等待：3000 ms（final_timeout_ms）　·　默认切换模式：关（toggle_mode = false）"
                color: themeBridge.textColor
                font.pixelSize: 12
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: "阈值存储目录：" + String(daemon.paths()["speech_tuning_dir"] || "")
                      + "（config.json 存 language / punctuation / vad / hold_threshold_ms / final_timeout_ms / toggle_mode）"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: "热词存储：同目录下 hotwords.json（JSON 字符串数组）。当前协议与控制面未暴露热词 / 阈值编辑接口，需直接编辑上述文件。"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }

        SettingsCard {
            title: "模型安装状态"
            subtitle: "调用 `cyime --json models list` 查看全部模型（含分类、版本、安装状态）"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: page.modelsLoading ? "读取中…" : "刷新模型列表"
                    enabled: !page.modelsLoading
                    onClicked: page.refreshModels()
                }
                Label {
                    Layout.fillWidth: true
                    text: page.modelsLoaded ? ("共 " + page.modelRows.length + " 个模型条目") : "尚未读取"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }

            Label {
                Layout.fillWidth: true
                visible: page.modelsLoaded && page.modelRows.length === 0
                text: "没有模型条目，或 CLI 暂不可用（详见上方提示）。"
                color: themeBridge.subtext
                font.pixelSize: 12
            }

            Repeater {
                model: page.modelRows

                delegate: Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: rowContent.implicitHeight + 14
                    radius: 8
                    color: themeBridge.panel
                    border.width: 1
                    border.color: themeBridge.border

                    ColumnLayout {
                        id: rowContent
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        spacing: 2

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            Label {
                                Layout.fillWidth: true
                                text: String(modelData.name || modelData.id || "（未命名模型）")
                                color: themeBridge.textColor
                                font.pixelSize: 13
                                font.bold: true
                                elide: Text.ElideRight
                            }
                            Label {
                                text: String(modelData.category || "")
                                color: themeBridge.subtext
                                font.pixelSize: 11
                            }
                            Label {
                                text: modelData.bundled === true ? "内置" : String(modelData.status || "")
                                color: String(modelData.status || "") === "installed" ? themeBridge.success
                                       : (String(modelData.status || "") === "update_available" ? themeBridge.warning : themeBridge.subtext)
                                font.pixelSize: 11
                            }
                            Label {
                                visible: modelData.active === true
                                text: "当前使用"
                                color: themeBridge.accent
                                font.pixelSize: 11
                                font.bold: true
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            text: "ID：" + String(modelData.id || "") + "　·　目录版本：" + String(modelData.version || "")
                                  + (modelData.installed_version ? ("　·　已装版本：" + String(modelData.installed_version)) : "")
                                  + "　·　大小：" + String(Math.round(Number(modelData.size_bytes || 0) / 1048576 * 10) / 10) + " MB"
                            color: themeBridge.subtext
                            font.pixelSize: 11
                            elide: Text.ElideRight
                        }
                    }
                }
            }

            Label {
                Layout.fillWidth: true
                text: "安装 / 校验 / 卸载 / 回滚请前往“模型”页。语音模型路径（daemon 解析）："
                      + String(daemon.paths()["models_dir"] || "")
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }
    }
}
