import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    property bool busy: false
    property string lastAction: ""
    property string logText: ""
    property bool logOk: true
    property string lastArchive: ""
    property int seq: 0

    function runBackup(label, args) {
        if (page.busy) {
            feedback.fail("上一条备份命令仍在执行，请稍候")
            return
        }
        page.busy = true
        page.lastAction = label
        page.logText = ""
        page.seq += 1
        daemon.runCliAsync("backup-action-" + page.seq, args, 300000)
        feedback.working("正在执行：" + label + " …")
    }

    function createBackup() {
        var kind = backupKindCombo.currentIndex === 0 ? "portable" : "full"
        var dest = String(destField.text || "").trim()
        var args = ["backup", "create"]
        args.push(kind === "portable" ? "--portable" : "--full")
        if (dest.length > 0) {
            args.push(dest)
        }
        if (kind === "full" && scopeCombo.currentIndex > 0) {
            args.push("--scope", scopeEntries[scopeCombo.currentIndex].id)
        }
        page.runBackup(kind === "portable" ? "创建便携备份（portable）" : "创建完整备份（full）", args)
    }

    function verifyBackup() {
        var file = String(verifyField.text || "").trim()
        if (file.length === 0) {
            feedback.fail("请先填写要校验的备份文件路径")
            return
        }
        page.runBackup("校验备份 " + file, ["backup", "verify", file])
    }

    function restoreBackup(dryRun) {
        var file = String(restoreField.text || "").trim()
        if (file.length === 0) {
            feedback.fail("请先填写要恢复的备份文件路径")
            return
        }
        var args = ["backup", "restore", file, "--mode", modeEntries[modeCombo.currentIndex].id]
        if (dryRun) {
            args.push("--dry-run")
        }
        page.runBackup((dryRun ? "预演恢复 " : "执行恢复 ") + file, args)
    }

    readonly property var scopeEntries: [
        { id: "all", label: "全部 (all)" },
        { id: "settings", label: "设置 (settings)" },
        { id: "rime", label: "Rime 用户目录 (rime_user)" },
        { id: "speech", label: "语音配置 (speech_config)" },
        { id: "models", label: "模型 (models)" }
    ]

    readonly property var modeEntries: [
        { id: "merge", label: "合并 (merge)" },
        { id: "replace", label: "覆盖 (replace)" },
        { id: "settings-only", label: "仅设置 (settings-only)" }
    ]

    Connections {
        target: daemon

        function onCliFinished(requestId, exitCode, output, result) {
            if (requestId.indexOf("backup-action-") !== 0) {
                return
            }
            page.busy = false
            var ok = result && result.ok
            page.logOk = ok
            var raw = output && output.length > 0 ? output : String((result && result.raw) || "")
            page.logText = (ok ? "成功" : "失败") + "：" + page.lastAction + "（退出码 " + exitCode + "）\n" + raw
            if (ok && result.data && result.data.archive_path) {
                page.lastArchive = String(result.data.archive_path)
                verifyField.text = page.lastArchive
                restoreField.text = page.lastArchive
            }
            if (ok) {
                feedback.success(page.lastAction + " 完成（退出码 " + exitCode + "）")
            } else {
                feedback.fail(page.lastAction + " 失败：" + (result && result.message ? result.message : ("退出码 " + exitCode)))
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
            title: "创建备份"
            subtitle: "portable 为单文件 JSON（设置 / 按键），full 为 ZIP 归档；默认保存在 " + String(daemon.paths()["backups_dir"] || "")

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "备份类型"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 100
                }
                ThemedComboBox {
                    id: backupKindCombo
                    Layout.preferredWidth: 260
                    model: ["便携备份 portable（JSON）", "完整备份 full（ZIP）"]
                }
                Label {
                    text: "范围"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    visible: backupKindCombo.currentIndex === 1
                }
                ThemedComboBox {
                    id: scopeCombo
                    Layout.preferredWidth: 240
                    visible: backupKindCombo.currentIndex === 1
                    textRole: "label"
                    model: page.scopeEntries
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    text: "输出路径（可选）"
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    Layout.preferredWidth: 100
                }
                TextField {
                    id: destField
                    Layout.fillWidth: true
                    Layout.maximumWidth: 520
                    placeholderText: "留空则使用默认备份目录与时间戳文件名"
                }
                Button {
                    text: page.busy ? "执行中…" : "创建备份"
                    enabled: !page.busy
                    highlighted: true
                    onClicked: page.createBackup()
                }
            }
            Label {
                Layout.fillWidth: true
                text: "对应命令：`cyime --json backup create --portable [OUT]` 或 `--full [OUT] [--scope <范围>]`"
                color: themeBridge.subtext
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }

        SettingsCard {
            title: "校验备份"
            subtitle: "对应命令：`cyime --json backup verify <file>`（.json 视为便携备份，其余视为 ZIP）"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                TextField {
                    id: verifyField
                    Layout.fillWidth: true
                    Layout.maximumWidth: 560
                    placeholderText: "备份文件路径，例如 /path/to/cyime-backup-*.zip"
                }
                Button {
                    text: "校验"
                    enabled: !page.busy
                    onClicked: page.verifyBackup()
                }
            }
        }

        SettingsCard {
            title: "恢复备份"
            subtitle: "对应命令：`cyime --json backup restore <file> --mode merge|replace|settings-only [--dry-run]`"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                TextField {
                    id: restoreField
                    Layout.fillWidth: true
                    Layout.maximumWidth: 560
                    placeholderText: "要恢复的备份文件路径"
                }
                ThemedComboBox {
                    id: modeCombo
                    Layout.preferredWidth: 220
                    textRole: "label"
                    model: page.modeEntries
                }
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Button {
                    text: "预演恢复（dry-run）"
                    enabled: !page.busy
                    onClicked: page.restoreBackup(true)
                }
                Button {
                    text: "执行恢复"
                    enabled: !page.busy
                    onClicked: page.restoreBackup(false)
                }
                Label {
                    Layout.fillWidth: true
                    text: "执行恢复会覆盖本地配置 / 文件，建议先使用 dry-run 查看冲突。"
                    color: themeBridge.warning
                    font.pixelSize: 11
                    wrapMode: Text.Wrap
                }
            }
        }

        SettingsCard {
            title: "备份命令输出"
            subtitle: page.busy ? ("正在执行：" + page.lastAction + " …")
                      : (page.logText.length > 0 ? page.lastAction
                         : (page.lastArchive.length > 0 ? ("最近归档：" + page.lastArchive) : "尚无命令输出"))

            Label {
                Layout.fillWidth: true
                visible: page.logText.length === 0
                text: page.busy ? "命令执行中，请稍候…" : "创建、校验或恢复备份后，CLI 的 JSON 输出会显示在这里。"
                color: themeBridge.subtext
                font.pixelSize: 12
            }
            Label {
                Layout.fillWidth: true
                visible: page.logText.length > 0
                text: page.logText
                color: page.logOk ? themeBridge.textColor : themeBridge.danger
                font.family: "monospace"
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }
    }
}
