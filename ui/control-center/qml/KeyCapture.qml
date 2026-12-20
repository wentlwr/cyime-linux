import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: root
    property var captureModel: null
    property string targetPath: ""
    property string currentSpec: ""
    property string displayOverride: ""
    property bool allowClear: true
    signal specEdited(string path, string spec)

    Layout.fillWidth: true
    implicitHeight: 44
    radius: 8
    color: capture.activeFocus ? themeBridge.selectedBg : themeBridge.panel
    border.width: 1
    border.color: capture.activeFocus ? themeBridge.accent : themeBridge.border

    function displaySpec() {
        if (!root.currentSpec || root.currentSpec.length === 0) {
            return "（未设置）"
        }
        if (root.captureModel) {
            var d = root.captureModel.displayName(root.currentSpec)
            if (d && d.length > 0) {
                return d
            }
        }
        return root.currentSpec
    }

    function shownText() {
        if (root.displayOverride.length > 0) {
            return root.displayOverride
        }
        return displaySpec()
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        spacing: 8
        Label {
            Layout.fillWidth: true
            text: root.shownText()
            color: (root.currentSpec.length > 0 || root.displayOverride.length > 0) ? themeBridge.textColor : themeBridge.subtext
            font.pixelSize: 13
            font.bold: root.currentSpec.length > 0 && root.displayOverride.length === 0
            elide: Text.ElideRight
        }
        Label {
            text: capture.activeFocus ? "按下新快捷键…（Esc 取消，Backspace 清除）" : "点击后按快捷键捕获"
            color: capture.activeFocus ? themeBridge.accent : themeBridge.subtext
            font.pixelSize: 11
        }
    }

    FocusScope {
        id: capture
        anchors.fill: parent
        focus: false
        activeFocusOnTab: true
        Keys.onPressed: function(event) {
            if (event.key === Qt.Key_Escape) {
                event.accepted = true
                capture.focus = false
                return
            }
            if (event.key === Qt.Key_Backspace || event.key === Qt.Key_Delete) {
                event.accepted = true
                if (root.allowClear) {
                    root.specEdited(root.targetPath, "")
                }
                capture.focus = false
                return
            }
            var spec = ""
            if (root.captureModel) {
                spec = root.captureModel.fromKeyEvent(event.key, event.modifiers, event.nativeVirtualKey, event.nativeScanCode)
            }
            if (spec && spec.length > 0) {
                root.specEdited(root.targetPath, spec)
                capture.focus = false
            }
            event.accepted = true
        }
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: capture.forceActiveFocus()
    }
}
