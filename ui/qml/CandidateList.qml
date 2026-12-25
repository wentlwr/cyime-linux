import QtQuick

// 候选列表：横向（候选条内）或纵向（扩展面板内）展示。
// 高亮由宿主通过 cursorIndex 驱动（引擎内的按键移动光标后回灌），
// 鼠标 hover 仅改变底色；点击发出 candidateClicked(pageIndex)。
Item {
    id: root
    objectName: "candidateList"

    property Theme theme: Theme { }
    property var candidates: []
    // 展示数组下标；-1 表示无高亮。
    property int cursorIndex: -1
    property bool horizontal: true
    property bool hasPrev: false
    property bool hasNext: false
    property int currentPage: -1
    property int totalPages: -1
    property bool showPageIndicator: true

    // index 为引擎候选页内索引（candidates[i].index，缺省为数组下标）。
    signal candidateClicked(int index)
    signal candidateHovered(int index)

    implicitWidth: horizontal ? hRoot.width : vcol.implicitWidth
    implicitHeight: horizontal ? hRoot.height : vcol.implicitHeight
    width: implicitWidth
    height: implicitHeight

    function activate(displayIndex) {
        if (!candidates || displayIndex < 0 || displayIndex >= candidates.length)
            return;
        var c = candidates[displayIndex];
        var pageIndex = (c && c.index !== undefined) ? c.index : displayIndex;
        candidateClicked(pageIndex);
    }

    function hover(displayIndex) {
        if (!candidates || displayIndex < 0 || displayIndex >= candidates.length) {
            candidateHovered(-1);
            return;
        }
        var c = candidates[displayIndex];
        candidateHovered((c && c.index !== undefined) ? c.index : displayIndex);
    }

    function candidateText(displayIndex) {
        if (!candidates || displayIndex < 0 || displayIndex >= candidates.length)
            return "";
        var c = candidates[displayIndex];
        return c && c.text !== undefined && c.text !== null ? String(c.text) : "";
    }

    readonly property real selectedRight: {
        var item = cursorIndex >= 0 && cursorIndex < cells.count ? cells.itemAt(cursorIndex) : null;
        return item ? item.x + item.width : 0;
    }

    function pageText() {
        if (totalPages > 1)
            return (currentPage >= 0 ? currentPage + 1 : 1) + "/" + totalPages;
        return "";
    }

    Item {
        id: hRoot
        visible: root.horizontal
        width: hbox.implicitWidth + (hPage.visible ? hPage.width + root.theme.candidateGap : 0)
        height: hbox.implicitHeight

        Row {
            id: hbox
            spacing: root.theme.candidateGap

            Repeater {
                id: cells
                model: root.candidates
                delegate: Rectangle {
                    id: hCell
                    objectName: "candidateCellH" + index
                    property bool selected: root.cursorIndex === index
                    property bool hovered: cellMouse.containsMouse
                    width: hInner.implicitWidth + 16
                    height: Math.max(hInner.implicitHeight + 8, root.theme.candidateFontSize + 14)
                    radius: root.theme.radiusCandidate
                    color: selected ? root.theme.highlightBg
                                    : (hovered ? root.theme.candidateBg : "transparent")
                    border.width: selected ? 1 : 0
                    border.color: root.theme.accent

                    Row {
                        id: hInner
                        anchors.centerIn: parent
                        spacing: 6

                        Text {
                            visible: text.length > 0
                            text: modelData.label === undefined || modelData.label === null ? "" : String(modelData.label)
                            color: hCell.selected ? root.theme.highlightFg : root.theme.commentFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: Math.max(10, root.theme.candidateFontSize - 2)
                        }
                        Text {
                            text: modelData.text === undefined || modelData.text === null ? "" : String(modelData.text)
                            color: hCell.selected ? root.theme.highlightFg : root.theme.candidateFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.candidateFontSize
                        }
                        Text {
                            visible: text.length > 0
                            text: modelData.comment || ""
                            color: hCell.selected ? root.theme.highlightFg : root.theme.commentFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: Math.max(10, root.theme.candidateFontSize - 3)
                        }
                    }

                    MouseArea {
                        id: cellMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.activate(index)
                        onEntered: root.hover(index)
                    }
                }
            }
        }

        Text {
            id: hPage
            visible: root.showPageIndicator && root.totalPages > 1
            x: hbox.implicitWidth + root.theme.candidateGap
            anchors.verticalCenter: hbox.verticalCenter
            text: root.pageText()
            color: root.theme.commentFg
            font.family: root.theme.fontFamily
            font.pixelSize: Math.max(10, root.theme.candidateFontSize - 3)
        }
    }

    Column {
        id: vcol
        visible: !root.horizontal
        spacing: root.theme.candidateGap

        Repeater {
            model: root.candidates
            delegate: Rectangle {
                id: vCell
                objectName: "candidateCellV" + index
                property bool selected: root.cursorIndex === index
                property bool hovered: vMouse.containsMouse
                width: Math.max(vInner.implicitWidth + 16, 120)
                height: Math.max(vInner.implicitHeight + 8, root.theme.candidateFontSize + 14)
                radius: root.theme.radiusCandidate
                color: selected ? root.theme.highlightBg
                                : (hovered ? root.theme.candidateBg : "transparent")
                border.width: selected ? 1 : 0
                border.color: root.theme.accent

                Row {
                    id: vInner
                    anchors.centerIn: parent
                    spacing: 6

                    Text {
                        visible: text.length > 0
                        text: modelData.label === undefined || modelData.label === null ? "" : String(modelData.label)
                        color: vCell.selected ? root.theme.highlightFg : root.theme.commentFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: Math.max(10, root.theme.candidateFontSize - 2)
                    }
                    Text {
                        text: modelData.text === undefined || modelData.text === null ? "" : String(modelData.text)
                        color: vCell.selected ? root.theme.highlightFg : root.theme.candidateFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.candidateFontSize
                    }
                    Text {
                        visible: text.length > 0
                        text: modelData.comment || ""
                        color: vCell.selected ? root.theme.highlightFg : root.theme.commentFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: Math.max(10, root.theme.candidateFontSize - 3)
                    }
                }

                MouseArea {
                    id: vMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.activate(index)
                    onEntered: root.hover(index)
                }
            }
        }

        Text {
            id: vPage
            visible: root.showPageIndicator && root.totalPages > 1
            text: root.pageText()
            color: root.theme.commentFg
            font.family: root.theme.fontFamily
            font.pixelSize: Math.max(10, root.theme.candidateFontSize - 3)
        }
    }
}
