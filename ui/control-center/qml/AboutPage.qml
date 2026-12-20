import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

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
            title: "关于 CyIME 控制中心"
            subtitle: "CyIME Linux 移植版 —— Fcitx5 + Qt6/QML + Rust core"

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: 14
                rowSpacing: 6

                Label { text: "应用版本"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: String(appInfo.version || "1.16.12"); color: themeBridge.textColor; font.pixelSize: 12 }
                Label { text: "控制面协议版本"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: "v" + String(appInfo.protocolVersion || 4); color: themeBridge.textColor; font.pixelSize: 12 }
                Label { text: "组件标识"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: "cyime-control-center"; color: themeBridge.textColor; font.pixelSize: 12 }
                Label { text: "Qt 运行时"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { text: String(appInfo.qtVersion || ""); color: themeBridge.textColor; font.pixelSize: 12 }
                Label { text: "源码数据目录"; color: themeBridge.subtext; font.pixelSize: 12 }
                Label { Layout.fillWidth: true; text: String(appInfo.sourceDataDir || ""); color: themeBridge.subtext; font.pixelSize: 12; wrapMode: Text.Wrap }
            }
        }

        SettingsCard {
            title: "功能组成"
            subtitle: "本应用为只负责配置与诊断的图形前端，不直接承载输入法引擎"

            Label {
                Layout.fillWidth: true
                text: "· 守护进程（cyime-daemon）：输入法引擎宿主，提供 control.sock 控制面\n· cyime CLI：命令行管理工具（models / backup / diagnose 等）\n· Fcitx5 面板：输入法前端接入，提供候选栏与符号输入\n· 本控制中心：配置编辑（General / Appearance / Keymap / Speech）、模型管理、备份、诊断"
                color: themeBridge.textColor
                font.pixelSize: 12
                lineHeight: 1.3
                wrapMode: Text.Wrap
            }
        }

        SettingsCard {
            title: "主题搜索路径"
            subtitle: "ThemeBridge 加载顺序：用户主题目录优先，其次系统/源码内置主题"

            Repeater {
                model: themeBridge.searchDirs

                delegate: Label {
                    Layout.fillWidth: true
                    text: String(modelData)
                    color: themeBridge.subtext
                    font.pixelSize: 12
                    wrapMode: Text.Wrap
                }
            }
            Label {
                Layout.fillWidth: true
                visible: themeBridge.warnings.length > 0
                text: "主题加载警告：" + themeBridge.warnings.join("；")
                color: themeBridge.warning
                font.pixelSize: 11
                wrapMode: Text.Wrap
            }
        }

        SettingsCard {
            title: "参考文档"
            subtitle: "仓库内文档与契约"

            Label {
                Layout.fillWidth: true
                text: "· docs/ARCHITECTURE.md（Front ends / cyime-ipc / XDG paths 节）\n· CYIME_LINUX_PORTING_PLAN.md §5 / §8\n· crates/cyime-protocol/src/ipc.rs（ControlRequest / ControlSuccess / ControlError）\n· crates/cyime-protocol/src/settings.rs（Config 全部字段）"
                color: themeBridge.textColor
                font.pixelSize: 12
                lineHeight: 1.3
                wrapMode: Text.Wrap
            }
        }
    }
}
