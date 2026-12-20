import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: bar
    property string message: ""
    property bool error: false

    visible: message.length > 0
    Layout.fillWidth: true
    implicitHeight: visible ? label.implicitHeight + 16 : 0
    radius: 8
    color: bar.error ? (themeBridge.dark ? "#3a2226" : "#fdecea") : (themeBridge.dark ? "#1d3329" : "#e8f6ee")
    border.width: 1
    border.color: bar.error ? themeBridge.danger : themeBridge.success

    function success(text) {
        bar.error = false
        bar.message = String(text)
    }
    function fail(text) {
        bar.error = true
        bar.message = String(text)
    }
    function working(text) {
        bar.error = false
        bar.message = String(text)
    }
    function clear() {
        bar.message = ""
        bar.error = false
    }
    function fromResult(result) {
        if (!result) {
            return
        }
        if (result.ok) {
            success(result.message || "操作成功")
        } else {
            fail(result.message || "操作失败")
        }
    }

    Label {
        id: label
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        text: bar.message
        color: bar.error ? themeBridge.danger : themeBridge.textColor
        font.pixelSize: 12
        wrapMode: Text.Wrap
        lineHeight: 1.25
        lineHeightMode: Text.ProportionalHeight
    }
}
