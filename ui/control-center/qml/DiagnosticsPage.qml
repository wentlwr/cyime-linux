import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    property string pingText: "尚未测试"
    property bool pingOk: false
    property string statsText: ""
    property bool statsOk: true
    property string diagnoseText: ""
    property bool diagnoseOk: true
    property bool cliBusy: false
    property bool pingBusy: false
    property bool statsBusy: false
    property string statsDaemonMessage: ""
    property int seq: 0

    function runPing() {
        if (page.pingBusy) {
            return
        }
        page.pingBusy = true
        page.seq += 1
        daemon.runRequestAsync("diag-ping-" + page.seq, ({ "type": "ping" }), 3000)
    }

    function loadStats() {
        if (page.statsBusy) {
            return
        }
        page.statsBusy = true
        page.statsText = ""
        page.statsDaemonMessage = ""
        page.seq += 1
        daemon.runRequestAsync("diag-stats-daemon-" + page.seq, ({ "type": "get_stats" }), 3000)
    }

    function runDiagnose() {
        if (page.cliBusy) {
            return
        }
        page.cliBusy = true
        page.seq += 1
        page.diagnoseText = ""
        daemon.runCliAsync("diag-diagnose-" + page.seq, ["diagnose"], 20000)
        feedback.working("正在执行 cyime --json diagnose …")
    }

    Connections {
        target: daemon

        function onCliFinished(requestId, exitCode, output, result) {
            if (requestId.indexOf("diag-stats-cli-") === 0) {
                page.statsBusy = false
                var c = result
                page.statsOk = c && c.ok
                page.statsText = JSON.stringify(c && c.ok ? c.data : (c || {}), null, 2)
                if (page.statsOk) {
                    feedback.success("stats 已通过 CLI 读取（cyime --json stats）")
                } else {
                    feedback.fail("读取 stats 失败：" + ((c && c.message) || page.statsDaemonMessage || "未知错误"))
                }
                return
            }
            if (requestId.indexOf("diag-diagnose-") !== 0) {
                return
            }
            page.cliBusy = false
            var ok = result && result.ok
            page.diagnoseOk = ok
            var raw = output && output.length > 0 ? output : String((result && result.raw) || "")
            page.diagnoseText = "退出码 " + exitCode + "：" + (ok ? "成功" : "失败") + "\n" + raw
            if (ok) {
                feedback.success("诊断完成（退出码 " + exitCode + "）")
            } else {
                feedback.fail("诊断失败：" + (result && result.message ? result.message : ("退出码 " + exitCode)))
            }
        }

        function onRequestFinished(requestId, result) {
            if (requestId.indexOf("diag-ping-") === 0) {
                page.pingBusy = false
                var r = result
                page.pingOk = r && r.ok
                if (page.pingOk) {
                    var payload = (r.payload && r.payload.payload !== undefined) ? r.payload.payload : r.payload
                    page.pingText = "守护进程响应正常　·　" + JSON.stringify(payload)
                    feedback.success("Ping 成功：" + page.pingText)
                } else {
                    page.pingText = "Ping 失败：" + ((r && (r.message || r.code)) || "未知错误")
                    feedback.fail(page.pingText)
                }
                return
            }
            if (requestId.indexOf("diag-stats-daemon-") === 0) {
                var s = result
                if (s && s.ok) {
                    page.statsBusy = false
                    page.statsOk = true
                    page.statsText = JSON.stringify(s.payload, null, 2)
                    feedback.success("stats 已从守护进程读取（get_stats）")
                } else {
                    page.statsDaemonMessage = (s && s.message) || ""
                    var n = Number(requestId.substring("diag-stats-daemon-".length)) || 0
                    daemon.runCliAsync("diag-stats-cli-" + n, ["stats"], 15000)
                }
            }
        }
    }

    Component.onCompleted: {
        if (!appInfo.smoke) {
            page.loadStats()
            page.runDiagnose()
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
            title: "守护进程连接"
            subtitle: "control.sock 协议 v" + String(appInfo.protocolVersion || 4) + "（4 字节大端长度 + UTF-8 JSON）"

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: 14
                rowSpacing: 6

                Label { text: "连接状态"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label {
                    text: daemon.connected ? "已连接" : "未连接"
                    color: daemon.connected ? themeBridge.success : themeBridge.warning
                    font.pixelSize: 12
                }
                Label { text: "当前模式"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: daemon.modeLabel; color: themeBridge.textColor; font.pixelSize: 12 }
                Label { text: "Unix 套接字"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { Layout.fillWidth: true; text: daemon.socketPath; color: themeBridge.textColor; font.pixelSize: 12; wrapMode: Text.Wrap }
                Label { text: "守护进程版本"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: daemon.serverVersion.length > 0 ? daemon.serverVersion : "（未连接）"; color: themeBridge.textColor; font.pixelSize: 12 }
                Label { text: "欢迎信息"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { Layout.fillWidth: true; text: daemon.serverInfo.length > 0 ? daemon.serverInfo : "（无）"; color: themeBridge.subtext; font.pixelSize: 12; wrapMode: Text.Wrap }
                Label { text: "cyime CLI"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: daemon.cliAvailable ? "可用" : "未找到（可通过 CYIME_BIN 指定路径）"; color: daemon.cliAvailable ? themeBridge.success : themeBridge.warning; font.pixelSize: 12 }
                Label { text: "最近错误"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { Layout.fillWidth: true; text: daemon.lastError.length > 0 ? daemon.lastError : "（无）"; color: daemon.lastError.length > 0 ? themeBridge.danger : themeBridge.subtext; font.pixelSize: 12; wrapMode: Text.Wrap }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: page.pingBusy ? "Ping 中…" : "Ping 守护进程"
                    enabled: !page.pingBusy
                    onClicked: page.runPing()
                }
                Label {
                    Layout.fillWidth: true
                    text: page.pingText
                    color: page.pingOk ? themeBridge.success : themeBridge.subtext
                    font.pixelSize: 12
                    wrapMode: Text.Wrap
                }
            }
        }

        SettingsCard {
            title: "路径信息"
            subtitle: "XdgPaths 解析结果（与 crates/cyime-protocol/src/paths.rs 一致）"

            Repeater {
                model: [
                    ["配置目录", "config_dir"],
                    ["配置文件", "config_file"],
                    ["数据目录", "data_dir"],
                    ["主题目录（用户）", "themes_dir"],
                    ["模型目录", "models_dir"],
                    ["语音调优目录", "speech_tuning_dir"],
                    ["备份目录", "backups_dir"],
                    ["状态目录", "state_dir"],
                    ["日志目录", "log_dir"],
                    ["诊断目录", "diagnostics_dir"],
                    ["运行时目录", "runtime_dir"],
                    ["控制套接字", "control_socket"],
                    ["系统数据目录", "system_data"]
                ]

                delegate: RowLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    Label {
                        text: String(modelData[0])
                        color: themeBridge.subtext
                        font.pixelSize: 12
                        Layout.preferredWidth: 150
                    }
                    Label {
                        Layout.fillWidth: true
                        text: String(daemon.paths()[modelData[1]] || "")
                        color: themeBridge.textColor
                        font.pixelSize: 12
                        wrapMode: Text.Wrap
                    }
                }
            }
        }

        SettingsCard {
            title: "统计数据（stats）"
            subtitle: "优先控制面 get_stats；守护进程不可用时回退 `cyime --json stats`"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: page.statsBusy ? "读取中…" : "重新读取 stats"
                    enabled: !page.statsBusy
                    onClicked: page.loadStats()
                }
                Label {
                    Layout.fillWidth: true
                    text: page.statsText.length > 0 ? (page.statsOk ? "已读取" : "读取失败，见下方 JSON") : "尚未读取"
                    color: page.statsOk ? themeBridge.subtext : themeBridge.danger
                    font.pixelSize: 11
                }
            }
            Label {
                Layout.fillWidth: true
                visible: page.statsText.length > 0
                text: page.statsText
                color: page.statsOk ? themeBridge.textColor : themeBridge.danger
                font.family: "monospace"
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }

        SettingsCard {
            title: "CLI 诊断（diagnose）"
            subtitle: "`cyime --json diagnose` 检查守护进程、配置、目录、模型目录、Rime、Fcitx5 与权限"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: page.cliBusy ? "诊断中…" : "运行诊断"
                    enabled: !page.cliBusy
                    onClicked: page.runDiagnose()
                }
                Label {
                    Layout.fillWidth: true
                    text: page.diagnoseText.length > 0 ? "" : "点击运行诊断，输出会显示在下方。"
                    color: themeBridge.subtext
                    font.pixelSize: 11
                }
            }
            Label {
                Layout.fillWidth: true
                visible: page.diagnoseText.length > 0
                text: page.diagnoseText
                color: page.diagnoseOk ? themeBridge.textColor : themeBridge.danger
                font.family: "monospace"
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }
    }
}
