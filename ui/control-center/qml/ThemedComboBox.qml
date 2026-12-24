import QtQuick
import QtQuick.Controls

ComboBox {
    id: control
    hoverEnabled: true

    delegate: ItemDelegate {
        id: itemDelegate
        required property int index

        width: ListView.view.width
        text: control.textAt(index)
        highlighted: control.highlightedIndex === index || itemDelegate.hovered
        hoverEnabled: true
        font.weight: control.currentIndex === index ? Font.DemiBold : Font.Normal
        font.pixelSize: control.font.pixelSize
        palette.text: themeBridge.textColor
        palette.highlightedText: themeBridge.textColor

        background: Rectangle {
            radius: 4
            color: itemDelegate.highlighted ? themeBridge.selectedBg : "transparent"
        }
    }
}
