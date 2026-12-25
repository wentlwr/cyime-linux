import QtQuick

// 符号大全：左侧分类、右侧分节符号网格，点击符号直接插入到当前应用。
Rectangle {
    id: root
    objectName: "symbolPanel"

    property Theme theme: Theme { }
    property var themeData: null
    onThemeDataChanged: {
        if (themeData && typeof themeData === "object")
            theme.applyTheme(themeData);
    }

    // C++ 注入：{ id, title, kind: symbol|emoji|kaomoji, hasAll, sections: [{ id, title, entries: [string] }] }
    property var groups: []
    property int activeGroup: 0
    property int activeSection: -1
    property var sectionChips: []
    property var visibleSections: []
    property string statusText: ""

    signal symbolChosen(string text)
    signal closeRequested()

    property var currentGroup: null
    property string groupKind: (currentGroup && currentGroup.kind !== undefined && currentGroup.kind !== null) ? String(currentGroup.kind) : "symbol"

    implicitWidth: 720
    implicitHeight: 500
    property int availableWidth: Screen.desktopAvailableWidth || 1920
    property int availableHeight: Screen.desktopAvailableHeight || 1080
    width: Math.min(implicitWidth, availableWidth)
    height: Math.min(implicitHeight, availableHeight)
    clip: true
    radius: theme.radiusPanel
    color: theme.panelBg
    border.width: 1
    border.color: theme.border

    function groupAt(i) {
        if (!groups || i < 0 || i >= groups.length)
            return null;
        return groups[i];
    }

    function selectGroup(i) {
        var g = groupAt(i);
        if (!g || !g.sections || g.sections.length === 0) {
            activeGroup = 0;
            currentGroup = null;
            activeSection = -1;
            sectionChips = [];
            visibleSections = [];
            return;
        }
        currentGroup = g;
        activeGroup = i;
        activeSection = (g.hasAll === true && g.sections.length > 1) ? -1 : 0;
        rebuildChips();
        refreshVisible();
        scrollToTop();
    }

    function selectSection(i) {
        var g = currentGroup;
        if (!g || i < -1 || i >= g.sections.length)
            return;
        activeSection = i;
        refreshVisible();
        scrollToTop();
    }

    function rebuildChips() {
        var g = currentGroup;
        var chips = [];
        if (g && g.sections) {
            if (g.hasAll === true && g.sections.length > 1)
                chips.push({ index: -1, title: "全部" });
            for (var i = 0; i < g.sections.length; ++i)
                chips.push({ index: i, title: g.sections[i].title });
        }
        sectionChips = chips;
    }

    function refreshVisible() {
        var g = currentGroup;
        var out = [];
        if (g && g.sections) {
            if (activeSection >= 0 && activeSection < g.sections.length) {
                out.push({ title: "", entries: g.sections[activeSection].entries });
            } else if (activeSection < 0) {
                for (var i = 0; i < g.sections.length; ++i) {
                    out.push({
                        title: g.sections.length > 1 ? g.sections[i].title : "",
                        entries: g.sections[i].entries
                    });
                }
            }
        }
        visibleSections = out;
    }

    function scrollToTop() {
        symbolScroll.contentY = 0;
    }

    function pick(value) {
        if (!value)
            return;
        statusText = "已插入 " + value;
        statusTimer.restart();
        symbolChosen(value);
    }

    onGroupsChanged: selectGroup(0)

    Timer {
        id: statusTimer
        interval: 1400
        onTriggered: root.statusText = ""
    }

    readonly property int framePad: theme.panelPadding + 2

    Item {
        id: header
        x: root.framePad
        y: root.framePad
        width: root.width - root.framePad * 2
        height: 30

        Text {
            id: titleText
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            text: "符号大全"
            color: root.theme.fg
            font.family: root.theme.fontFamily
            font.pixelSize: root.theme.fontSize + 3
            font.bold: true
        }

        Text {
            anchors.left: titleText.right
            anchors.leftMargin: 14
            anchors.right: closeButton.left
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            visible: root.statusText.length > 0
            text: root.statusText
            elide: Text.ElideRight
            color: root.theme.accent
            font.family: root.theme.fontFamily
            font.pixelSize: root.theme.fontSize - 1
        }

        PanelCloseButton {
            id: closeButton
            objectName: "symbolCloseButton"
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            theme: root.theme
            onClicked: root.closeRequested()
        }
    }

    Item {
        id: body
        x: root.framePad
        y: header.y + header.height + 10
        width: root.width - root.framePad * 2
        height: root.height - body.y - root.framePad

        Rectangle {
            id: sidebar
            objectName: "symbolSidebar"
            width: 112
            height: body.height
            radius: root.theme.radiusCandidate
            color: root.theme.candidateBg
            border.width: 1
            border.color: root.theme.border

            ListView {
                id: groupList
                anchors.fill: parent
                anchors.margins: 6
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: root.groups
                spacing: 2

                delegate: Rectangle {
                    width: groupList.width
                    height: 33
                    radius: 6
                    color: root.activeGroup === index
                           ? root.theme.highlightBg
                           : (groupMouse.containsMouse ? root.theme.border : "transparent")

                    Text {
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.right: parent.right
                        anchors.rightMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData.title
                        elide: Text.ElideRight
                        color: root.activeGroup === index ? root.theme.highlightFg : root.theme.fg
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.fontSize
                        font.bold: root.activeGroup === index
                    }

                    MouseArea {
                        id: groupMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.selectGroup(index)
                    }
                }
            }
        }

        Rectangle {
            id: mainBox
            x: sidebar.width + 10
            y: 0
            width: body.width - x
            height: body.height
            radius: root.theme.radiusCandidate
            color: root.theme.candidateBg
            border.width: 1
            border.color: root.theme.border

            Flow {
                id: chipFlow
                x: 10
                y: 8
                width: mainBox.width - 20
                spacing: 6
                visible: root.sectionChips.length > 1

                Repeater {
                    model: root.sectionChips
                    delegate: Rectangle {
                        objectName: "symbolSectionChip"
                        width: chipText.implicitWidth + 20
                        height: 26
                        radius: 13
                        color: root.activeSection === modelData.index
                               ? root.theme.highlightBg
                               : (chipMouse.containsMouse ? root.theme.border : "transparent")
                        border.width: 1
                        border.color: root.activeSection === modelData.index ? root.theme.accent : root.theme.border

                        Text {
                            id: chipText
                            anchors.centerIn: parent
                            text: modelData.title
                            color: root.activeSection === modelData.index ? root.theme.highlightFg : root.theme.commentFg
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.fontSize - 2
                        }

                        MouseArea {
                            id: chipMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.selectSection(modelData.index)
                        }
                    }
                }
            }

            Flickable {
                id: symbolScroll
                objectName: "symbolFlick"
                x: 10
                y: root.sectionChips.length > 1 ? chipFlow.height + 18 : 8
                width: mainBox.width - 20
                height: mainBox.height - y - 8
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                contentWidth: width
                contentHeight: contentColumn.height

                Column {
                    id: contentColumn
                    width: symbolScroll.width
                    spacing: 12

                    Repeater {
                        model: root.visibleSections
                        delegate: Column {
                            width: contentColumn.width
                            spacing: 6

                            Text {
                                visible: modelData.title !== undefined && modelData.title.length > 0
                                text: modelData.title !== undefined ? modelData.title : ""
                                color: root.theme.commentFg
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.fontSize - 1
                                font.bold: true
                            }

                            Flow {
                                width: parent.width
                                spacing: 6

                                Repeater {
                                    model: modelData.entries
                                    delegate: SymbolCell {
                                        cellTheme: root.theme
                                        kind: root.groupKind
                                        value: modelData
                                        onPicked: function(value) {
                                            root.pick(value);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Rectangle {
                visible: symbolScroll.contentHeight > symbolScroll.height
                x: symbolScroll.x + symbolScroll.width + 2
                y: symbolScroll.y + symbolScroll.visibleArea.yPosition * symbolScroll.height
                width: 4
                height: Math.max(28, symbolScroll.visibleArea.heightRatio * symbolScroll.height)
                radius: 2
                color: root.theme.border
                opacity: 0.85
            }
        }
    }

    component PanelCloseButton: Rectangle {
        id: closeBtn
        property Theme theme: Theme { }
        signal clicked()

        width: 26
        height: 26
        radius: 6
        color: closeMouse.pressed ? theme.accent : (closeMouse.containsMouse ? theme.highlightBg : "transparent")

        Text {
            anchors.centerIn: parent
            text: "×"
            color: closeMouse.containsMouse ? theme.highlightFg : theme.fg
            font.family: theme.fontFamily
            font.pixelSize: theme.fontSize + 4
        }

        MouseArea {
            id: closeMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: closeBtn.clicked()
        }
    }

    component SymbolCell: Rectangle {
        id: cell
        property Theme cellTheme: Theme { }
        property string kind: "symbol"
        property string value: ""
        signal picked(string value)

        readonly property bool emojiMode: kind === "emoji"
        readonly property bool kaomojiMode: kind === "kaomoji"

        width: Math.min(260, Math.max(emojiMode ? 42 : (kaomojiMode ? 64 : 38), label.implicitWidth + 16))
        height: emojiMode ? 42 : (kaomojiMode ? 34 : 38)
        radius: 6
        color: cellMouse.containsMouse ? cellTheme.highlightBg : cellTheme.candidateBg
        border.width: 1
        border.color: cellMouse.containsMouse ? cellTheme.accent : cellTheme.border

        Text {
            id: label
            anchors.centerIn: parent
            width: Math.min(implicitWidth, cell.width - 10)
            text: cell.value
            horizontalAlignment: Text.AlignHCenter
            elide: cell.kaomojiMode ? Text.ElideRight : Text.ElideNone
            wrapMode: Text.NoWrap
            color: cellMouse.containsMouse ? cellTheme.highlightFg : cellTheme.candidateFg
            font.family: cellTheme.fontFamily
            font.pixelSize: cell.emojiMode ? 24 : (cell.kaomojiMode ? 14 : 20)
        }

        MouseArea {
            id: cellMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: cell.picked(cell.value)
        }
    }
}
