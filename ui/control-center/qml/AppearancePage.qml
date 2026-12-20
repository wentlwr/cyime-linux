import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth
    contentHeight: content.implicitHeight + 36

    readonly property var fields: settingsBridge.fields
    readonly property string configuredTheme: String(page.fields["appearance.theme"] || "")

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
            title: "候选窗口主题"
            subtitle: "主题来自 $CYIME_DATA_DIR/themes、源码 data/themes 与安装目录 share/cyime/themes；点击卡片即可设为候选窗口主题"

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Label {
                    Layout.fillWidth: true
                    text: "当前配置主题：" + (page.configuredTheme.length > 0 ? page.configuredTheme : "（未设置）")
                          + "　·　预览主题：" + (themeBridge.activeId.length > 0 ? themeBridge.activeId : "（无）")
                    color: themeBridge.textColor
                    font.pixelSize: 13
                    elide: Text.ElideRight
                }
                Button {
                    text: "重新加载主题目录"
                    onClicked: {
                        themeBridge.reload()
                        feedback.success("已重新扫描主题目录，共 " + themeBridge.themes.length + " 个主题")
                    }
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
            Label {
                Layout.fillWidth: true
                visible: themeBridge.themes.length === 0
                text: "未在主题目录中找到可用主题。请检查 $CYIME_DATA_DIR/themes 或安装后的 share/cyime/themes。"
                color: themeBridge.warning
                font.pixelSize: 12
                wrapMode: Text.Wrap
            }
        }

        Flow {
            Layout.fillWidth: true
            spacing: 14

            Repeater {
                model: themeBridge.themes

                delegate: Rectangle {
                    id: themeCard
                    width: Math.max(280, Math.min(420, Math.floor((page.availableWidth - 42) / 2)))
                    height: cardColumn.implicitHeight + 24
                    radius: 10
                    color: themeBridge.card
                    border.width: modelData.id === page.configuredTheme ? 2 : 1
                    border.color: modelData.id === page.configuredTheme ? themeBridge.accent : themeBridge.border

                    ColumnLayout {
                        id: cardColumn
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 12
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            Label {
                                Layout.fillWidth: true
                                text: (modelData.name && modelData.name.length > 0) ? modelData.name : modelData.id
                                color: themeBridge.textColor
                                font.pixelSize: 15
                                font.bold: true
                                elide: Text.ElideRight
                            }
                            Label {
                                text: modelData.id === page.configuredTheme ? "当前配置" : ""
                                visible: modelData.id === page.configuredTheme
                                color: themeBridge.accent
                                font.pixelSize: 11
                            }
                            Label {
                                text: modelData.dark ? "深色" : "浅色"
                                color: themeBridge.subtext
                                font.pixelSize: 11
                            }
                        }

                        CandidatePreview {
                            Layout.fillWidth: true
                            theme: modelData
                            highlighted: modelData.id === page.configuredTheme
                        }

                        Label {
                            Layout.fillWidth: true
                            text: "ID：" + modelData.id + "　半径：" + modelData.metrics.panelRadius + " / " + modelData.metrics.candidateRadius
                            color: themeBridge.subtext
                            font.pixelSize: 11
                            elide: Text.ElideRight
                        }
                        Label {
                            Layout.fillWidth: true
                            text: "字体：" + (modelData.fonts.family || "（未指定）")
                            color: themeBridge.subtext
                            font.pixelSize: 11
                            elide: Text.ElideRight
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            Button {
                                text: modelData.id === themeBridge.activeId ? "预览中" : "预览"
                                onClicked: {
                                    themeBridge.setActiveTheme(modelData.id)
                                    feedback.success("正在预览主题 " + modelData.id)
                                }
                            }
                            Button {
                                text: modelData.id === page.configuredTheme ? "已设为配置主题" : "设为候选窗口主题"
                                enabled: modelData.id !== page.configuredTheme
                                highlighted: modelData.id !== page.configuredTheme
                                onClicked: {
                                    settingsBridge.set("appearance.theme", modelData.id)
                                    themeBridge.setActiveTheme(modelData.id)
                                    feedback.success("已将候选窗口主题设为 " + modelData.id + "（点击右上角“应用配置”保存）")
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
