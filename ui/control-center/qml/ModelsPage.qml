import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    property var models: []
    property bool listLoaded: false
    property bool loading: false
    property bool busy: false
    property string lastAction: ""
    property string logText: ""
    property bool logOk: true
    property int seq: 0

    function requestList() {
        if (page.loading) {
            return
        }
        page.loading = true
        daemon.runCliAsync("models-list-refresh", ["models", "list"], 20000)
    }

    function runAction(label, args) {
        if (page.busy) {
            feedback.fail("上一条命令仍在执行，请稍候")
            return
        }
        page.busy = true
        page.lastAction = label
        page.logText = ""
        page.seq += 1
        daemon.runCliAsync("models-action-" + page.seq, args, 600000)
        feedback.working("正在执行：" + label + " …")
    }

    function describe(argsList) {
        return "cyime --json " + argsList.join(" ")
    }

    Connections {
        target: daemon

        function onCliFinished(requestId, exitCode, output, result) {
            if (requestId === "models-list-refresh") {
                page.loading = false
                page.listLoaded = true
                if (result && result.ok && result.data !== undefined && result.data !== null && typeof result.data.length === "number" && typeof result.data !== "string") {
                    page.models = Array.from(result.data)
                    feedback.success("模型列表已刷新，共 " + page.models.length + " 个条目")
                } else {
                    page.models = []
                    feedback.fail("读取模型列表失败：" + (result && result.message ? result.message : "未知错误"))
                    page.logText = String(output || (result && result.raw) || "")
                    page.logOk = false
                }
                return
            }
            if (requestId.indexOf("models-action-") === 0) {
                page.busy = false
                var ok = result && result.ok
                page.logOk = ok
                var raw = output && output.length > 0 ? output : String((result && result.raw) || "")
                page.logText = (ok ? "成功" : "失败") + "：" + page.lastAction + "（退出码 " + exitCode + "）\n" + raw
                if (ok) {
                    settingsBridge.refresh()
                    feedback.success(page.lastAction + " 完成（退出码 " + exitCode + "）")
                } else {
                    feedback.fail(page.lastAction + " 失败：" + (result && result.message ? result.message : ("退出码 " + exitCode)))
                }
                page.requestList()
            }
        }
    }

    Component.onCompleted: {
        if (!appInfo.smoke) {
            page.requestList()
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
            title: "模型管理"
            subtitle: "通过 `cyime --json models <list|install|verify|uninstall|rollback> <id>` 管理本地模型；需要守护进程的版本回滚在离线时可能失败"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: page.loading ? "读取中…" : "刷新列表"
                    enabled: !page.loading && !page.busy
                    onClicked: page.requestList()
                }
                Label {
                    Layout.fillWidth: true
                    text: (page.listLoaded ? ("共 " + page.models.length + " 个模型") : "尚未读取模型列表")
                          + "　·　模型目录：" + String(daemon.paths()["models_dir"] || "")
                    color: themeBridge.subtext
                    font.pixelSize: 11
                    elide: Text.ElideRight
                }
            }
        }

        Repeater {
            model: page.models

            delegate: SettingsCard {
                id: modelCard
                readonly property var model: modelData
                readonly property bool hasInstalled: modelData.installed_version !== undefined
                                                      && modelData.installed_version !== null
                                                      && String(modelData.installed_version).length > 0
                readonly property bool isBundled: modelData.bundled === true
                readonly property bool isActive: modelData.active === true
                readonly property bool isSpeech: String(modelData.category || "") === "speech"
                readonly property string state: String(modelData.status || "")

                title: String(modelData.name || modelData.id || "（未命名模型）")
                subtitle: "ID：" + String(modelData.id || "") + "　·　分类：" + String(modelData.category || "")
                          + "　·　目录版本：" + String(modelData.version || "")
                          + (hasInstalled ? ("　·　已装版本：" + String(modelData.installed_version)) : "　·　未安装")
                          + "　·　大小：" + String(Math.round(Number(modelData.size_bytes || 0) / 1048576 * 10) / 10) + " MB"

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Label {
                        text: state === "installed" ? (modelCard.isBundled ? "已内置" : "已安装")
                              : (state === "update_available" ? "有可用更新"
                                 : (state === "verifying" ? "校验中" : "未安装"))
                        color: state === "installed" ? themeBridge.success
                               : (state === "update_available" ? themeBridge.warning : themeBridge.subtext)
                        font.pixelSize: 12
                    }
                    Label {
                        visible: modelCard.isActive
                        text: "当前使用"
                        color: themeBridge.accent
                        font.pixelSize: 12
                        font.bold: true
                    }
                    Label {
                        Layout.fillWidth: true
                        text: String(modelData.description || "")
                        color: themeBridge.subtext
                        font.pixelSize: 11
                        elide: Text.ElideRight
                    }
                }
                Label {
                    Layout.fillWidth: true
                    visible: !!modelData.installed_path
                    text: "安装路径：" + String(modelData.installed_path || "")
                    color: themeBridge.subtext
                    font.pixelSize: 11
                    elide: Text.ElideRight
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Button {
                        text: "安装"
                        enabled: !page.busy && modelCard.state !== "installed"
                        onClicked: page.runAction("安装模型 " + modelCard.model.id, ["models", "install", String(modelCard.model.id)])
                    }
                    Button {
                        visible: modelCard.isSpeech
                        text: "设为当前"
                        enabled: !page.busy && modelCard.hasInstalled && !modelCard.isActive
                        onClicked: page.runAction("切换当前语音模型 " + modelCard.model.id, ["models", "activate", String(modelCard.model.id)])
                    }
                    Button {
                        text: "校验"
                        enabled: !page.busy && modelCard.hasInstalled
                        onClicked: page.runAction("校验模型 " + modelCard.model.id, ["models", "verify", String(modelCard.model.id)])
                    }
                    Button {
                        text: "卸载"
                        enabled: !page.busy && modelCard.hasInstalled && !modelCard.isBundled
                        onClicked: page.runAction("卸载模型 " + modelCard.model.id, ["models", "uninstall", String(modelCard.model.id)])
                    }
                    Button {
                        text: "回滚"
                        enabled: !page.busy && modelCard.hasInstalled && !modelCard.isBundled
                        onClicked: page.runAction("回滚模型 " + modelCard.model.id, ["models", "rollback", String(modelCard.model.id)])
                    }
                    Label {
                        Layout.fillWidth: true
                        text: String(modelData.runtime || "")
                        color: themeBridge.subtext
                        font.pixelSize: 11
                        horizontalAlignment: Text.AlignRight
                    }
                }
            }
        }

        SettingsCard {
            title: "命令输出"
            subtitle: page.busy ? ("正在执行：" + page.lastAction + " …") : (page.logText.length > 0 ? page.lastAction : "尚无命令输出")

            Label {
                Layout.fillWidth: true
                visible: page.logText.length === 0
                text: page.busy ? "命令执行中，请稍候…" : "点击上方按钮执行模型操作后，结果会显示在这里。"
                color: themeBridge.subtext
                font.pixelSize: 12
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(240, Math.max(60, logLabel.implicitHeight + 20))
                visible: page.logText.length > 0
                clip: true

                Label {
                    id: logLabel
                    width: content.width - 20
                    padding: 10
                    text: page.logText
                    color: page.logOk ? themeBridge.textColor : themeBridge.danger
                    font.family: "monospace"
                    font.pixelSize: 11
                    wrapMode: Text.Wrap
                }
            }
        }
    }
}
