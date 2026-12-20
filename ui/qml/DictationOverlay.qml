import QtQuick

// 按住说话浮层。状态机：idle → recording(pressed) → transient partial/error →
// idle; 需要常驻提示时直接绑定 partialText / errorText / stop()。
Rectangle {
    id: root
    objectName: "dictationOverlay"

    property Theme theme: Theme { }
    property var themeData: null
    onThemeDataChanged: {
        if (themeData && typeof themeData === "object")
            theme.applyTheme(themeData);
    }

    property bool pressed: false
    property string partialText: ""
    property string errorText: ""
    property int elapsedMs: 0

    readonly property string state: errorText.length > 0 ? "error"
                                          : (pressed ? "recording"
                                                     : (partialText.length > 0 ? "partial" : "idle"))
    // 仅录音中脉冲，其余状态静态，避免无意义的常驻动画。
    readonly property bool pulsing: state === "recording"

    signal pressStarted()
    signal pressEnded()
    signal cancelled()

    function start() {
        errorText = "";
        batchText = "";
        elapsedMs = 0;
        timer.elapsed = 0;
        pressed = true;
        timer.start();
        pressStarted();
    }

    function stop() {
        var wasPressed = pressed;
        pressed = false;
        if (timer.running) {
            timer.stop();
            elapsedMs = timer.elapsed;
            timer.elapsed = 0;
        }
        if (wasPressed)
            pressEnded();
    }

    function resetTimer() {
        if (timer.running) {
            timer.stop();
            timer.elapsed = 0;
        }
        elapsedMs = 0;
    }

    function updatePartial(text) {
        if (text === undefined || text === null)
            return;
        batchText = String(text);
        partialText = batchText;
    }

    function setError(text) {
        errorText = (text === undefined || text === null) ? "" : String(text);
        pressed = false;
    }

    function cancel() {
        pressed = false;
        partialText = "";
        batchText = "";
        errorText = "";
        elapsedMs = 0;
        if (timer.running) {
            timer.stop();
            timer.elapsed = 0;
        }
        cancelled();
    }

    function reset() {
        pressed = false;
        partialText = "";
        batchText = "";
        errorText = "";
        elapsedMs = 0;
        if (timer.running) {
            timer.stop();
            timer.elapsed = 0;
        }
    }

    function applyTheme(data) {
        if (data && typeof data === "object")
            theme.applyTheme(data);
    }

    function formatElapsed(ms) {
        var total = Math.max(0, Math.floor(ms / 1000));
        var m = Math.floor(total / 60);
        var s = total % 60;
        return (m < 10 ? "0" : "") + m + ":" + (s < 10 ? "0" : "") + s;
    }

    property string batchText: ""

    implicitWidth: 320
    implicitHeight: content.implicitHeight + theme.panelPadding * 2 + 2
    width: implicitWidth
    height: implicitHeight
    radius: theme.radiusPanel
    color: theme.panelBg
    border.width: 1
    border.color: state === "error" ? theme.error : (state === "recording" ? theme.accent : theme.border)

    Timer {
        id: timer
        interval: 100
        repeat: true
        property int elapsed: 0
        onTriggered: {
            elapsed += interval;
            root.elapsedMs = elapsed;
        }
    }

    Column {
        id: content
        x: theme.panelPadding + 1
        y: theme.panelPadding + 1
        width: root.width - theme.panelPadding * 2 - 2
        spacing: theme.candidateGap

        Item {
            width: parent.width
            height: 44

            Item {
                id: pulseDot
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                width: 18
                height: 18

                Rectangle {
                    anchors.centerIn: parent
                    width: Math.min(18, 6 + pulseRing.scale * 10)
                    height: width
                    radius: width / 2
                    color: root.theme.accent
                    opacity: Math.max(0, 1 - pulseRing.scale * 1.1)
                }
                Rectangle {
                    id: pulseRing
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    radius: 9
                    color: "transparent"
                    border.width: 1.5
                    border.color: root.theme.accent
                    opacity: 0
                    scale: 0.6
                }
                Rectangle {
                    anchors.centerIn: parent
                    width: 6
                    height: 6
                    radius: 3
                    color: root.state === "error" ? root.theme.error
                           : (root.state === "recording" ? root.theme.accent : root.theme.commentFg)
                }
            }

            Text {
                id: stateText
                anchors.left: pulseDot.right
                anchors.leftMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                text: root.state === "error" ? "听写出错"
                      : (root.state === "recording" ? "正在聆听…"
                         : (root.state === "partial" ? "听写结果"
                                                     : "按住说话"))
                color: root.theme.fg
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.fontSize
                font.bold: true
            }
            Text {
                anchors.left: stateText.right
                anchors.leftMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                visible: root.state === "recording"
                text: root.formatElapsed(root.elapsedMs)
                color: root.theme.accent
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.fontSize
                font.bold: true
            }
            Text {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: "Ctrl+D 取消"
                color: root.theme.commentFg
                font.family: root.theme.fontFamily
                font.pixelSize: Math.max(10, root.theme.fontSize - 4)
            }
        }

        Rectangle {
            width: parent.width
            height: bodyText.implicitHeight + 14
            radius: root.theme.radiusCandidate
            color: root.theme.candidateBg
            border.width: 1
            border.color: root.state === "error" ? root.theme.error : root.theme.border

            Text {
                id: bodyText
                x: 10
                y: 7
                width: parent.width - 20
                wrapMode: Text.Wrap
                maximumLineCount: 4
                elide: Text.ElideRight
                text: root.state === "error" ? root.errorText
                      : (root.partialText.length > 0 ? root.partialText : "按住快捷键开始说话…")
                color: root.state === "error" ? root.theme.error
                       : (root.partialText.length > 0 ? root.theme.candidateFg : root.theme.commentFg)
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.fontSize
            }
        }
    }

    SequentialAnimation {
        running: root.pulsing
        loops: Animation.Infinite
        onRunningChanged: {
            if (!running) {
                pulseRing.scale = 0.6;
                pulseRing.opacity = 0;
            }
        }
        ParallelAnimation {
            NumberAnimation { target: pulseRing; property: "scale"; from: 0.6; to: 1.4; duration: 900; easing.type: Easing.OutQuad }
            NumberAnimation { target: pulseRing; property: "opacity"; from: 0.75; to: 0.0; duration: 900; easing.type: Easing.OutQuad }
        }
    }
}
