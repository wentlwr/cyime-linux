import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: bar
    property string message: ""
    property bool error: false
    property bool busy: false
    property int autoHideMs: 4500

    readonly property string state: busy ? "busy" : (error ? "error" : "success")
    readonly property color stateColor: busy ? themeBridge.accent
                                             : (error ? themeBridge.danger : themeBridge.success)

    visible: message.length > 0
    opacity: visible ? 1 : 0
    Layout.fillWidth: true
    implicitHeight: visible ? label.implicitHeight + 18 : 0
    radius: 8
    color: busy ? (themeBridge.dark ? "#202b40" : "#eaf0ff")
                : (error ? (themeBridge.dark ? "#3a2226" : "#fdecea")
                         : (themeBridge.dark ? "#1d3329" : "#e8f6ee"))
    border.width: 1
    border.color: stateColor

    Behavior on opacity {
        NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
    }

    function present() {
        if (bar.message.length === 0) {
            return
        }
        pulseAnim.restart()
    }
    function success(text) {
        autoTimer.stop()
        bar.busy = false
        bar.error = false
        bar.message = String(text)
        bar.present()
        if (bar.autoHideMs > 0) {
            autoTimer.restart()
        }
    }
    function fail(text) {
        autoTimer.stop()
        bar.busy = false
        bar.error = true
        bar.message = String(text)
        bar.present()
    }
    function working(text) {
        autoTimer.stop()
        bar.busy = true
        bar.error = false
        bar.message = String(text)
        bar.present()
    }
    function clear() {
        autoTimer.stop()
        bar.message = ""
        bar.error = false
        bar.busy = false
    }
    function fromResult(result) {
        if (!result) {
            fail("操作未返回结果")
            return
        }
        var ok = result.ok === true || result.ok === 1 || result.ok === "true"
        if (ok) {
            success(result.message || "操作成功")
        } else {
            fail(result.message || "操作失败")
        }
    }

    Timer {
        id: autoTimer
        interval: bar.autoHideMs
        repeat: false
        onTriggered: bar.clear()
    }

    SequentialAnimation {
        id: pulseAnim
        NumberAnimation {
            target: indicator
            property: "scale"
            from: 0.6
            to: 1.12
            duration: 150
            easing.type: Easing.OutBack
        }
        NumberAnimation {
            target: indicator
            property: "scale"
            to: 1.0
            duration: 110
            easing.type: Easing.OutCubic
        }
        NumberAnimation {
            target: label
            property: "opacity"
            from: 0.35
            to: 1.0
            duration: 160
        }
    }

    SequentialAnimation {
        id: busyPulse
        running: bar.busy && bar.visible
        loops: Animation.Infinite
        NumberAnimation {
            target: indicator
            property: "opacity"
            from: 1.0
            to: 0.35
            duration: 520
            easing.type: Easing.InOutSine
        }
        NumberAnimation {
            target: indicator
            property: "opacity"
            from: 0.35
            to: 1.0
            duration: 520
            easing.type: Easing.InOutSine
        }
        onStopped: indicator.opacity = 1.0
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 12
        anchors.topMargin: 8
        anchors.bottomMargin: 8
        spacing: 9

        Rectangle {
            id: indicator
            Layout.preferredWidth: 22
            Layout.preferredHeight: 22
            Layout.alignment: Qt.AlignVCenter
            radius: 11
            color: bar.stateColor

            Label {
                anchors.centerIn: parent
                text: bar.busy ? "…" : (bar.error ? "!" : "✓")
                color: "#ffffff"
                font.pixelSize: bar.busy ? 14 : 13
                font.bold: true
            }
        }

        Label {
            id: label
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignVCenter
            text: bar.message
            color: bar.error ? (themeBridge.dark ? "#ffb4ac" : themeBridge.danger)
                             : themeBridge.textColor
            font.pixelSize: 13
            font.weight: Font.Medium
            wrapMode: Text.Wrap
            lineHeight: 1.25
            lineHeightMode: Text.ProportionalHeight
        }
    }
}
