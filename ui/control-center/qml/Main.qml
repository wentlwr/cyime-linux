import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
    width: 1160
    height: 780
    minimumWidth: 920
    minimumHeight: 620
    visible: true
    title: "CyIME 控制中心"
    color: themeBridge.bg

    property int currentPage: 0
    readonly property int pageCount: navModel.count
    readonly property string currentPageTitle: {
        var idx = root.currentPage
        if (idx < 0 || idx >= navModel.count) {
            return ""
        }
        return navModel.get(idx).navTitle
    }
    readonly property string currentPageHint: {
        var idx = root.currentPage
        if (idx < 0 || idx >= navModel.count) {
            return ""
        }
        return navModel.get(idx).navHint
    }
    readonly property string currentSource: {
        var idx = root.currentPage
        if (idx < 0 || idx >= navModel.count) {
            return ""
        }
        return navModel.get(idx).pageFile
    }

    palette.window: themeBridge.bg
    palette.windowText: themeBridge.textColor
    palette.base: themeBridge.panel
    palette.alternateBase: themeBridge.card
    palette.text: themeBridge.textColor
    palette.placeholderText: themeBridge.subtext
    palette.button: themeBridge.card
    palette.buttonText: themeBridge.textColor
    palette.brightText: themeBridge.accentText
    palette.highlight: themeBridge.accent
    palette.highlightedText: themeBridge.accentText
    palette.toolTipBase: themeBridge.panel
    palette.toolTipText: themeBridge.textColor
    palette.link: themeBridge.accent

    function syncThemeFromConfig() {
        var id = settingsBridge.fields["appearance.theme"]
        if (!id) {
            return
        }
        var t = themeBridge.theme(String(id))
        if (t && t.id && t.id.length > 0) {
            themeBridge.setActiveTheme(t.id)
        }
    }

    function syncUiModeFromConfig() {
        themeBridge.setDarkMode(settingsBridge.fields["appearance.dark_mode"] === true)
    }

    Connections {
        target: settingsBridge
        function onConfigChanged() {
            root.syncThemeFromConfig()
            root.syncUiModeFromConfig()
        }
    }

    Component.onCompleted: {
        root.syncThemeFromConfig()
        root.syncUiModeFromConfig()
        if (!appInfo.smoke) {
            var r = settingsBridge.refresh()
            if (r && r.message) {
                globalBar.fromResult(r)
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: 212
            color: themeBridge.panel
            border.width: 1
            border.color: themeBridge.border

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 14
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    Layout.bottomMargin: 6
                    spacing: 9
                    Rectangle {
                        width: 32
                        height: 32
                        radius: 8
                        color: themeBridge.accent
                        Label {
                            anchors.centerIn: parent
                            text: "C"
                            color: themeBridge.accentText
                            font.bold: true
                            font.pixelSize: 17
                        }
                    }
                    ColumnLayout {
                        spacing: 0
                        Layout.fillWidth: true
                        Label {
                            text: "CyIME 控制中心"
                            color: themeBridge.textColor
                            font.bold: true
                            font.pixelSize: 14
                        }
                        Label {
                            text: "v" + appInfo.version
                            color: themeBridge.subtext
                            font.pixelSize: 11
                        }
                    }
                }

                ListView {
                    id: navList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 3
                    boundsBehavior: Flickable.StopAtBounds
                    model: ListModel {
                        id: navModel
                        ListElement { navTitle: "通用"; navHint: "输入习惯、界面选项与输入方案"; pageFile: "GeneralPage.qml" }
                        ListElement { navTitle: "外观"; navHint: "主题配色与候选栏预览"; pageFile: "AppearancePage.qml" }
                        ListElement { navTitle: "快捷键"; navHint: "按键捕获与语音触发键"; pageFile: "KeymapPage.qml" }
                        ListElement { navTitle: "语音"; navHint: "听写、转录与热词存储"; pageFile: "SpeechPage.qml" }
                        ListElement { navTitle: "模型"; navHint: "模型安装、校验、卸载与回滚"; pageFile: "ModelsPage.qml" }
                        ListElement { navTitle: "备份"; navHint: "创建、校验与恢复备份"; pageFile: "BackupPage.qml" }
                        ListElement { navTitle: "诊断"; navHint: "守护进程状态、统计与诊断"; pageFile: "DiagnosticsPage.qml" }
                        ListElement { navTitle: "关于"; navHint: "版本与协议信息"; pageFile: "AboutPage.qml" }
                    }
                    delegate: Rectangle {
                        width: navList.width
                        height: 42
                        radius: 8
                        color: index === root.currentPage
                               ? themeBridge.selectedBg
                               : (navMouse.containsMouse ? (themeBridge.dark ? "#2b3246" : "#eef1f7") : "transparent")

                        Label {
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.leftMargin: 12
                            anchors.rightMargin: 10
                            text: navTitle
                            color: index === root.currentPage ? themeBridge.selectedText : themeBridge.textColor
                            font.pixelSize: 13
                            font.bold: index === root.currentPage
                            elide: Text.ElideRight
                        }

                        MouseArea {
                            id: navMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.currentPage = index
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: statusColumn.implicitHeight + 18
                    radius: 8
                    color: themeBridge.card
                    border.width: 1
                    border.color: themeBridge.border

                    ColumnLayout {
                        id: statusColumn
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 10
                        spacing: 3

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Rectangle {
                                width: 8
                                height: 8
                                radius: 4
                                color: daemon.connected ? themeBridge.success : themeBridge.danger
                            }
                            Label {
                                Layout.fillWidth: true
                                text: daemon.connected ? "守护进程已连接" : "守护进程离线"
                                color: themeBridge.textColor
                                font.pixelSize: 12
                                elide: Text.ElideRight
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            text: daemon.modeLabel
                            color: themeBridge.subtext
                            font.pixelSize: 10
                            wrapMode: Text.Wrap
                        }
                        Label {
                            Layout.fillWidth: true
                            text: settingsBridge.sourceLabel
                            color: themeBridge.subtext
                            font.pixelSize: 10
                            wrapMode: Text.Wrap
                        }
                    }
                }

                Label {
                    Layout.fillWidth: true
                    text: "Qt " + appInfo.qtVersion + " · 协议 v" + appInfo.protocolVersion
                    color: themeBridge.muted
                    font.pixelSize: 10
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 66
                color: themeBridge.bg

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 18
                    anchors.rightMargin: 18
                    spacing: 10

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        Label {
                            Layout.fillWidth: true
                            text: root.currentPageTitle
                            color: themeBridge.textColor
                            font.pixelSize: 19
                            font.bold: true
                            elide: Text.ElideRight
                        }
                        Label {
                            Layout.fillWidth: true
                            text: root.currentPageHint
                            color: themeBridge.subtext
                            font.pixelSize: 11
                            elide: Text.ElideRight
                        }
                    }

                    Rectangle {
                        visible: settingsBridge.dirty
                        implicitWidth: dirtyLabel.implicitWidth + 16
                        implicitHeight: 26
                        radius: 13
                        color: themeBridge.selectedBg
                        Label {
                            id: dirtyLabel
                            anchors.centerIn: parent
                            text: "● 有未应用的更改"
                            color: themeBridge.warning
                            font.pixelSize: 11
                        }
                    }

                    Button {
                        text: "放弃更改"
                        enabled: settingsBridge.dirty
                        onClicked: globalBar.fromResult(settingsBridge.discard())
                    }
                    Button {
                        text: "刷新配置"
                        enabled: !settingsBridge.dirty
                        onClicked: globalBar.fromResult(settingsBridge.refresh())
                    }
                    Button {
                        text: "应用配置"
                        highlighted: true
                        enabled: settingsBridge.dirty
                        onClicked: globalBar.fromResult(settingsBridge.apply())
                    }
                }
            }

            FeedbackBar {
                id: globalBar
                Layout.fillWidth: true
                Layout.leftMargin: 18
                Layout.rightMargin: 18
                Layout.bottomMargin: 8
            }

            Loader {
                id: pageLoader
                Layout.fillWidth: true
                Layout.fillHeight: true
                source: root.currentSource
            }
        }
    }
}
