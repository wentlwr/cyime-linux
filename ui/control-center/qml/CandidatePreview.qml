import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: preview
    property var theme: ({})
    property bool highlighted: false

    readonly property var colors: preview.theme.colors || ({})
    readonly property var metrics: preview.theme.metrics || ({})
    readonly property var fonts: preview.theme.fonts || ({})
    readonly property var previewData: preview.theme.preview || ({})
    readonly property string fontFamily: preview.fonts.family ? preview.fonts.family : ""

    function colorOf(key, fallback) {
        var v = preview.colors[key]
        if (v && String(v).length > 0) {
            return String(v)
        }
        return fallback
    }

    function metricOf(key, fallback) {
        var v = preview.metrics[key]
        if (v === undefined || v === null) {
            return fallback
        }
        return v
    }

    Layout.fillWidth: true
    implicitHeight: panel.implicitHeight + 20
    radius: metricOf("windowRadius", 12)
    color: colorOf("background", "#1b1f2a")
    border.width: highlighted ? 2 : 1
    border.color: highlighted ? colorOf("accent", "#6c8cff") : colorOf("border", "#3a4257")

    ColumnLayout {
        id: panel
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 10
        spacing: metricOf("candidateGap", 6)

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: preeditLabel.implicitHeight + 10
            radius: metricOf("candidateRadius", 8)
            color: colorOf("preedit_bg", colorOf("card", "#2a3042"))
            Label {
                id: preeditLabel
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                text: preview.previewData.preedit || ""
                color: colorOf("preedit_text", colorOf("text", "#f2f4f8"))
                font.family: preview.fontFamily
                font.pixelSize: Math.max(10, metricOf("fontSize", 15))
                elide: Text.ElideRight
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: metricOf("candidateGap", 6)

            Repeater {
                model: preview.previewData.candidates || []
                delegate: Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: Math.max(28, preview.metricOf("candidateFontSize", 15) + 14)
                    radius: preview.metricOf("candidateRadius", 8)
                    color: index === 0
                           ? preview.colorOf("selected_bg", "#33405f")
                           : preview.colorOf("card", "#2a3042")
                    border.width: index === 0 ? 1 : 0
                    border.color: preview.colorOf("accent", "#6c8cff")

                    Label {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        text: (modelData.label || (index + 1)) + ". " + (modelData.text || "")
                        color: index === 0
                               ? preview.colorOf("selected_text", preview.colorOf("text", "#f2f4f8"))
                               : preview.colorOf("text", "#f2f4f8")
                        font.family: preview.fontFamily
                        font.pixelSize: Math.max(10, preview.metricOf("candidateFontSize", 15))
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }
}
