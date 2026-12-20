import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: card
    property string title: ""
    property string subtitle: ""
    default property alias bodyData: body.data

    Layout.fillWidth: true
    implicitHeight: layout.implicitHeight + 28
    radius: 10
    color: themeBridge.card
    border.width: 1
    border.color: themeBridge.border

    ColumnLayout {
        id: layout
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 14
        spacing: 10

        Label {
            Layout.fillWidth: true
            text: card.title
            visible: card.title.length > 0
            color: themeBridge.textColor
            font.pixelSize: 15
            font.bold: true
        }
        Label {
            Layout.fillWidth: true
            text: card.subtitle
            visible: card.subtitle.length > 0
            color: themeBridge.subtext
            font.pixelSize: 12
            wrapMode: Text.Wrap
        }
        ColumnLayout {
            id: body
            Layout.fillWidth: true
            spacing: 10
        }
    }
}
