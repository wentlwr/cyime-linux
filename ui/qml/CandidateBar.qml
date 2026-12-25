import QtQuick

// CyIME 候选条：两行布局。第一行 preedit（含光标）+ aux 标签/状态；
// 第二行候选列表 + 上/下页 + 扩展按钮。宿主（fcitx5-cyime-ui）负责窗口定位与显隐。
Rectangle {
    id: root
    objectName: "candidateBar"

    property Theme theme: Theme { }
    property var themeData: null
    onThemeDataChanged: {
        if (themeData && typeof themeData === "object")
            theme.applyTheme(themeData);
    }

    // preedit 文本与 UTF-16 光标位置（-1 不显示光标）。
    property string preedit: ""
    property int preeditCursor: -1
    // auxUp（输入状态/标签）与 auxDown（辅助状态）。
    property string auxLabel: ""
    property string auxStatus: ""
    // InputPanel::overlayMessage 的临时提示。
    property string overlayMessage: ""
    // 来自 InputContext::statusArea() 的状态标签（如输入法组名/状态）。
    property string statusText: ""
    // 展示数组：{ label, text, comment, index }；index 为引擎页内索引。
    property var candidates: []
    property int cursorIndex: -1
    property bool hasPrev: false
    property bool hasNext: false
    property int currentPage: -1
    property int totalPages: -1
    property bool extendedActive: false
    property bool symbolActive: false

    signal candidateClicked(int index)
    signal pageRequested(bool next)
    signal expandClicked()
    signal symbolRequested()

    readonly property int safeCursor: preeditCursor < 0 ? 0 : Math.max(0, Math.min(preeditCursor, preedit.length))
    readonly property string cursorBefore: preeditCursor >= 0 ? preedit.slice(0, safeCursor) : ""
    readonly property string cursorAfter: preeditCursor >= 0 ? preedit.slice(safeCursor) : ""
    readonly property bool hasPreeditLine: preedit.length > 0 || auxLabel.length > 0 || auxStatus.length > 0 || overlayMessage.length > 0 || statusText.length > 0
    readonly property bool hasCandidateLine: root.hasPreeditLine || (root.candidates && root.candidates.length > 0)

    function activateCandidate(displayIndex) {
        candidateList.activate(displayIndex);
    }

    function requestPage(next) {
        pageRequested(next);
    }

    function applyTheme(data) {
        if (data && typeof data === "object")
            theme.applyTheme(data);
    }

    function candidateSummary() {
        var out = [];
        if (!candidates)
            return out;
        for (var i = 0; i < candidates.length; ++i) {
            var c = candidates[i];
            var label = c.label === undefined || c.label === null ? "" : String(c.label);
            var text = c.text === undefined || c.text === null ? "" : String(c.text);
            var comment = c.comment === undefined || c.comment === null ? "" : String(c.comment);
            var idx = c.index === undefined ? i : c.index;
            out.push(label + "|" + text + "|" + comment + "|" + idx);
        }
        return out;
    }

    radius: theme.radiusPanel
    color: theme.panelBg
    border.width: 1
    border.color: theme.border
    implicitWidth: content.implicitWidth + theme.panelPadding * 2 + 2
    implicitHeight: content.implicitHeight + theme.panelPadding * 2 + 2
    property int availableWidth: Screen.desktopAvailableWidth || 1920
    property int availableHeight: Screen.desktopAvailableHeight || 1080
    width: Math.min(implicitWidth, availableWidth)
    height: Math.min(implicitHeight, availableHeight)
    clip: true

    readonly property int innerLimit: Math.max(1, availableWidth - 2 * theme.panelPadding - 2)

    TextMetrics {
        id: preeditMetrics
        font.family: theme.fontFamily
        font.pixelSize: theme.fontSize
        text: "国Ag"
    }

    Column {
        id: content
        x: theme.panelPadding + 1
        y: theme.panelPadding + 1
        spacing: 4

        Flickable {
            visible: root.hasPreeditLine
            width: Math.min(preeditRow.implicitWidth, root.innerLimit)
            height: preeditRow.implicitHeight
            contentWidth: preeditRow.implicitWidth
            contentHeight: height
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            contentX: Math.min(Math.max(0, contentWidth - width),
                               Math.max(0, preeditSplit.x + beforeCaret.width + 4 - width))

            Row {
                id: preeditRow
                objectName: "preeditRow"
                spacing: 4

                Text {
                    visible: root.auxLabel.length > 0
                    text: root.auxLabel
                    color: root.theme.accent
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.fontSize
                    font.bold: true
                }

                Text {
                    visible: root.auxStatus.length > 0
                    text: root.auxStatus
                    color: root.theme.commentFg
                    font.family: root.theme.fontFamily
                    font.pixelSize: Math.max(10, root.theme.fontSize - 2)
                }

                Text {
                    visible: root.preedit.length > 0 && root.preeditCursor < 0
                    text: root.preedit
                    color: root.theme.preeditFg
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.fontSize
                }

                Row {
                    id: preeditSplit
                    visible: root.preedit.length > 0 && root.preeditCursor >= 0
                    spacing: 0

                    Text {
                        id: beforeCaret
                        text: root.cursorBefore
                        color: root.theme.preeditFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.fontSize
                    }
                    Rectangle {
                        width: 2
                        height: preeditMetrics.height
                        radius: 1
                        color: root.theme.accent
                    }
                    Text {
                        text: root.cursorAfter
                        color: root.theme.preeditFg
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.fontSize
                    }
                }

                Text {
                    visible: root.overlayMessage.length > 0
                    text: root.overlayMessage
                    color: root.theme.commentFg
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.fontSize
                    font.italic: true
                    elide: Text.ElideRight
                    width: Math.min(implicitWidth, 260)
                }

                Text {
                    visible: root.statusText.length > 0
                    text: root.statusText
                    color: root.theme.commentFg
                    font.family: root.theme.fontFamily
                    font.pixelSize: Math.max(10, root.theme.fontSize - 2)
                    elide: Text.ElideRight
                    width: Math.min(implicitWidth, 160)
                }
            }

        }

        Row {
            id: candidateRow
            objectName: "candidateRow"
            visible: root.hasCandidateLine
            spacing: 6

            Flickable {
                visible: root.candidates && root.candidates.length > 0
                width: Math.min(candidateList.width, Math.max(1, root.innerLimit - 64 -
                                (pager.visible ? pager.width + candidateRow.spacing : 0)))
                height: candidateList.height
                contentWidth: candidateList.width
                contentHeight: height
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                contentX: Math.max(0, Math.min(contentWidth - width,
                                               candidateList.selectedRight - width))

                CandidateList {
                    id: candidateList
                    theme: root.theme
                    candidates: root.candidates
                    cursorIndex: root.cursorIndex
                    hasPrev: root.hasPrev
                    hasNext: root.hasNext
                    currentPage: root.currentPage
                    totalPages: root.totalPages
                    horizontal: true
                    onCandidateClicked: function (index) {
                        root.candidateClicked(index);
                    }
                }

            }

            Row {
                id: pager
                visible: root.hasPrev || root.hasNext
                spacing: 2

                BarButton {
                    objectName: "prevPageButton"
                    theme: root.theme
                    glyph: "‹"
                    enabled: root.hasPrev
                    onClicked: root.requestPage(false)
                }
                BarButton {
                    objectName: "nextPageButton"
                    theme: root.theme
                    glyph: "›"
                    enabled: root.hasNext
                    onClicked: root.requestPage(true)
                }
            }

            BarButton {
                objectName: "symbolButton"
                theme: root.theme
                glyph: "符"
                active: root.symbolActive
                onClicked: root.symbolRequested()
            }

            BarButton {
                objectName: "expandButton"
                theme: root.theme
                glyph: root.extendedActive ? "▴" : "▾"
                active: root.extendedActive
                onClicked: root.expandClicked()
            }
        }
    }

    component BarButton: Rectangle {
        id: btn
        property Theme theme: Theme { }
        property string glyph: ""
        property bool active: false
        signal clicked()

        width: 26
        height: 26
        radius: 6
        color: mouse.pressed ? theme.accent : (mouse.containsMouse ? theme.highlightBg : "transparent")
        opacity: btn.enabled ? 1.0 : 0.35

        Text {
            anchors.centerIn: parent
            text: btn.glyph
            color: btn.active ? theme.accent : theme.fg
            font.family: theme.fontFamily
            font.pixelSize: theme.fontSize + 1
        }

        MouseArea {
            id: mouse
            anchors.fill: parent
            hoverEnabled: true
            enabled: btn.enabled
            acceptedButtons: Qt.LeftButton
            cursorShape: Qt.PointingHandCursor
            onClicked: btn.clicked()
        }
    }
}
