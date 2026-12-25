import QtQuick

// 扩展面板：候选详情、aux 过滤码、全部候选、整句候选（sentence editor）与分段候选（span）。
// allCandidates 为跨页全局候选，index 为 BulkCandidateList::candidateFromAll 的全局序号；
// sentenceCandidates / spanCandidates 由引擎扩展数据注入（无数据时显示占位）。
Rectangle {
    id: root
    objectName: "extendedPanel"

    property Theme theme: Theme { }
    property var themeData: null
    onThemeDataChanged: {
        if (themeData && typeof themeData === "object")
            theme.applyTheme(themeData);
    }

    // { index(全局), label, text, comment }
    property var allCandidates: []
    // { index, label, text, comment }；当前高亮候选，null 表示未选择。
    property var detail: null
    // auxDown 等过滤码/辅助码。
    property string auxFilter: ""
    // 整句编辑候选：{ label, text, comment }
    property var sentenceCandidates: []
    // 分段（span）候选：{ label, text, comment }
    property var spanCandidates: []

    signal candidateClicked(int index)
    signal sentenceCandidateClicked(int index)
    signal spanCandidateClicked(int index)
    signal closeRequested()

    readonly property int detailIndex: (detail && detail.index !== undefined) ? detail.index : -1
    readonly property string detailLabel: (detail && detail.label !== undefined && detail.label !== null) ? String(detail.label) : ""
    readonly property string detailText: (detail && detail.text !== undefined && detail.text !== null) ? String(detail.text) : ""
    readonly property string detailComment: (detail && detail.comment !== undefined && detail.comment !== null) ? String(detail.comment) : ""

    function activateAll(displayIndex) {
        if (!allCandidates || displayIndex < 0 || displayIndex >= allCandidates.length)
            return;
        var c = allCandidates[displayIndex];
        candidateClicked((c && c.index !== undefined) ? c.index : displayIndex);
    }

    function activateSentence(i) {
        if (sentenceCandidates && i >= 0 && i < sentenceCandidates.length)
            sentenceCandidateClicked(i);
    }

    function activateSpan(i) {
        if (spanCandidates && i >= 0 && i < spanCandidates.length)
            spanCandidateClicked(i);
    }

    function applyTheme(data) {
        if (data && typeof data === "object")
            theme.applyTheme(data);
    }

    function allCandidateText(displayIndex) {
        if (!allCandidates || displayIndex < 0 || displayIndex >= allCandidates.length)
            return "";
        var c = allCandidates[displayIndex];
        return c && c.text !== undefined && c.text !== null ? String(c.text) : "";
    }

    implicitWidth: 380
    implicitHeight: col.implicitHeight + theme.panelPadding * 2 + 2
    property int availableWidth: Screen.desktopAvailableWidth || 1920
    property int availableHeight: Screen.desktopAvailableHeight || 1080
    width: Math.min(implicitWidth, availableWidth)
    height: Math.min(implicitHeight, availableHeight)
    clip: true
    radius: theme.radiusPanel
    color: theme.panelBg
    border.width: 1
    border.color: theme.border

    Flickable {
        anchors.fill: parent
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        contentWidth: width
        contentHeight: root.implicitHeight

        Column {
            id: col
            x: theme.panelPadding + 1
            y: theme.panelPadding + 1
            width: root.width - theme.panelPadding * 2 - 2
            spacing: 8

            Item {
                width: col.width
                height: 24

                Text {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    text: "扩展面板"
                    color: root.theme.fg
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.fontSize
                    font.bold: true
                }
                SmallButton {
                    objectName: "extendedCloseButton"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    theme: root.theme
                    label: "×"
                    onClicked: root.closeRequested()
                }
            }

            SectionTitle {
                theme: root.theme
                text: "候选详情"
            }

            Rectangle {
                id: detailCard
                width: col.width
                height: detailCol.implicitHeight + 16
                radius: root.theme.radiusCandidate
                color: root.theme.candidateBg
                border.width: 1
                border.color: root.theme.border

                Column {
                    id: detailCol
                    x: 10
                    y: 8
                    width: detailCard.width - 20
                    spacing: 4

                    Row {
                        spacing: 6

                        Text {
                            visible: root.detailLabel.length > 0
                            text: root.detailLabel
                            color: root.theme.accent
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.fontSize
                            font.bold: true
                        }
                        Text {
                            visible: root.detailIndex >= 0
                            text: "#" + root.detailIndex
                            color: root.theme.commentFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: Math.max(10, root.theme.fontSize - 3)
                        }
                    }

                    Text {
                        width: detailCol.width
                        text: root.detailText.length > 0 ? root.detailText : "未选择候选"
                        color: root.detailText.length > 0 ? root.theme.fg : root.theme.commentFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.fontSize + 2
                        font.bold: root.detailText.length > 0
                        wrapMode: Text.WrapAnywhere
                    }

                    Text {
                        visible: root.detailComment.length > 0
                        width: detailCol.width
                        text: root.detailComment
                        color: root.theme.commentFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: Math.max(10, root.theme.fontSize - 2)
                        wrapMode: Text.WordWrap
                    }
                }
            }

            SectionTitle {
                theme: root.theme
                visible: root.auxFilter.length > 0
                text: "过滤码"
            }

            Rectangle {
                visible: root.auxFilter.length > 0
                width: col.width
                height: filterText.implicitHeight + 12
                radius: root.theme.radiusCandidate
                color: root.theme.candidateBg
                border.width: 1
                border.color: root.theme.border

                Text {
                    id: filterText
                    x: 8
                    y: 6
                    width: parent.width - 16
                    text: root.auxFilter
                    color: root.theme.accent
                    font.family: root.theme.fontFamily
                    font.pixelSize: Math.max(10, root.theme.fontSize - 1)
                    wrapMode: Text.WrapAnywhere
                }
            }

            SectionTitle {
                theme: root.theme
                text: "全部候选（" + root.allCandidates.length + "）"
            }

            ListView {
                id: allList
                width: col.width
                height: Math.min(allList.contentHeight, 180)
                visible: root.allCandidates.length > 0
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: root.allCandidates

                delegate: Rectangle {
                    id: allCell
                    objectName: "allCandidateCell" + index
                    required property var modelData
                    required property int index
                    property bool selected: modelData.index === root.detailIndex
                    width: allList.width
                    height: Math.max(allRow.implicitHeight + 6, root.theme.candidateFontSize + 12)
                    radius: root.theme.radiusCandidate
                    color: selected ? root.theme.highlightBg
                         : (allMouse.containsMouse ? root.theme.candidateBg : "transparent")

                    Row {
                        id: allRow
                        x: 6
                        y: 3
                        width: allCell.width - 12
                        spacing: 6

                        Text {
                            width: 24
                            text: modelData.label === undefined || modelData.label === null ? "" : String(modelData.label)
                            elide: Text.ElideRight
                            color: allCell.selected ? root.theme.highlightFg : root.theme.commentFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: Math.max(10, root.theme.candidateFontSize - 2)
                        }
                        Text {
                            width: Math.max(20, allRow.width - 24 - 6)
                            text: modelData.text === undefined || modelData.text === null ? "" : String(modelData.text)
                            elide: Text.ElideRight
                            color: allCell.selected ? root.theme.highlightFg : root.theme.candidateFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.candidateFontSize
                        }
                    }

                    MouseArea {
                        id: allMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.activateAll(index)
                    }
                }
            }

            Text {
                visible: root.allCandidates.length === 0
                text: "暂无候选"
                color: root.theme.commentFg
                font.family: root.theme.fontFamily
                font.pixelSize: Math.max(10, root.theme.fontSize - 3)
            }

            SectionTitle {
                theme: root.theme
                text: "整句候选（" + root.sentenceCandidates.length + "）"
            }

            Column {
                width: col.width
                spacing: 2
                visible: root.sentenceCandidates.length > 0

                Repeater {
                    model: root.sentenceCandidates
                    delegate: Rectangle {
                        id: sentenceCell
                        objectName: "sentenceCandidateCell" + index
                        property bool selected: root.detailIndex >= 0 && modelData.index === root.detailIndex
                        width: col.width
                        height: Math.max(sentenceRow.implicitHeight + 6, root.theme.candidateFontSize + 12)
                        radius: root.theme.radiusCandidate
                        color: selected ? root.theme.highlightBg
                                        : (sentenceMouse.containsMouse ? root.theme.candidateBg : "transparent")

                        Row {
                            id: sentenceRow
                            x: 6
                            y: 3
                            width: sentenceCell.width - 12
                            spacing: 6

                            Text {
                                width: 24
                                text: modelData.label === undefined || modelData.label === null ? "" : String(modelData.label)
                                elide: Text.ElideRight
                                color: sentenceCell.selected ? root.theme.highlightFg : root.theme.commentFg
                                font.family: root.theme.fontFamily
                                font.pixelSize: Math.max(10, root.theme.candidateFontSize - 2)
                            }
                            Text {
                                width: Math.max(20, sentenceRow.width - 24 - 6)
                                text: modelData.text === undefined || modelData.text === null ? "" : String(modelData.text)
                                elide: Text.ElideRight
                                color: sentenceCell.selected ? root.theme.highlightFg : root.theme.candidateFg
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.candidateFontSize
                            }
                        }

                        MouseArea {
                            id: sentenceMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            acceptedButtons: Qt.LeftButton
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.activateSentence(index)
                        }
                    }
                }
            }

            Text {
                visible: root.sentenceCandidates.length === 0
                text: "暂无整句候选"
                color: root.theme.commentFg
                font.family: root.theme.fontFamily
                font.pixelSize: Math.max(10, root.theme.fontSize - 3)
            }

            SectionTitle {
                theme: root.theme
                text: "分段候选（" + root.spanCandidates.length + "）"
            }

            Column {
                width: col.width
                spacing: 2
                visible: root.spanCandidates.length > 0

                Repeater {
                    model: root.spanCandidates
                    delegate: Rectangle {
                        id: spanCell
                        objectName: "spanCandidateCell" + index
                        property bool selected: root.detailIndex >= 0 && modelData.index === root.detailIndex
                        width: col.width
                        height: Math.max(spanRow.implicitHeight + 6, root.theme.candidateFontSize + 12)
                        radius: root.theme.radiusCandidate
                        color: selected ? root.theme.highlightBg
                                        : (spanMouse.containsMouse ? root.theme.candidateBg : "transparent")

                        Row {
                            id: spanRow
                            x: 6
                            y: 3
                            width: spanCell.width - 12
                            spacing: 6

                            Text {
                                width: 24
                                text: modelData.label === undefined || modelData.label === null ? "" : String(modelData.label)
                                elide: Text.ElideRight
                                color: spanCell.selected ? root.theme.highlightFg : root.theme.commentFg
                                font.family: root.theme.fontFamily
                                font.pixelSize: Math.max(10, root.theme.candidateFontSize - 2)
                            }
                            Text {
                                width: Math.max(20, spanRow.width - 24 - 6)
                                text: modelData.text === undefined || modelData.text === null ? "" : String(modelData.text)
                                elide: Text.ElideRight
                                color: spanCell.selected ? root.theme.highlightFg : root.theme.candidateFg
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.candidateFontSize
                            }
                        }

                        MouseArea {
                            id: spanMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            acceptedButtons: Qt.LeftButton
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.activateSpan(index)
                        }
                    }
                }
            }

            Text {
                visible: root.spanCandidates.length === 0
                text: "暂无分段候选"
                color: root.theme.commentFg
                font.family: root.theme.fontFamily
                font.pixelSize: Math.max(10, root.theme.fontSize - 3)
            }
        }

    }

    component SectionTitle: Text {
        property Theme theme: Theme { }
        color: theme.commentFg
        font.family: theme.fontFamily
        font.pixelSize: Math.max(10, theme.fontSize - 4)
        font.bold: true
        font.letterSpacing: 1
    }

    component SmallButton: Rectangle {
        id: sbtn
        property Theme theme: Theme { }
        property string label: ""
        signal clicked()

        width: Math.max(sbtnText.implicitWidth + 14, 24)
        height: 22
        radius: Math.max(4, theme.radiusCandidate - 2)
        color: smouse.pressed ? theme.accent : (smouse.containsMouse ? theme.highlightBg : "transparent")
        border.width: 1
        border.color: theme.border

        Text {
            id: sbtnText
            anchors.centerIn: parent
            text: sbtn.label
            color: theme.fg
            font.family: theme.fontFamily
            font.pixelSize: Math.max(10, theme.fontSize - 2)
        }

        MouseArea {
            id: smouse
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton
            cursorShape: Qt.PointingHandCursor
            onClicked: sbtn.clicked()
        }
    }
}
