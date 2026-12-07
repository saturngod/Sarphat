import QtQuick
import QtQuick.Controls

// Drop-down in the app's style: bordered field with a chevron.
ComboBox {
    id: control
    hoverEnabled: true
    implicitWidth: 200
    implicitHeight: 32
    leftPadding: 12
    rightPadding: 32
    font.pixelSize: 13
    contentItem: Text {
        text: control.displayText
        font: control.font
        color: app.palette.text
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    indicator: Icon {
        x: control.width - width - 10
        y: (control.height - height) / 2
        iconName: "chevron-down"
        size: 14
        color: app.palette.textMuted
    }
    background: Rectangle {
        radius: 8
        color: control.hovered ? app.palette.surface : app.palette.bg
        border.width: control.visualFocus ? 2 : 1
        border.color: control.visualFocus ? app.palette.accent : app.palette.border
    }
    delegate: ItemDelegate {
        required property int index
        required property var modelData
        width: control.width - 8
        x: 4
        height: 30
        highlighted: control.highlightedIndex === index
        contentItem: Text {
            text: modelData
            font: control.font
            color: app.palette.text
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
        }
        background: Rectangle {
            radius: 6
            color: highlighted ? app.palette.surface2 : "transparent"
        }
    }
    popup: Popup {
        y: control.height + 4
        width: control.width
        padding: 4
        // Long lists (many microphones, fonts) scroll instead of running off the window.
        implicitHeight: Math.min(contentItem.implicitHeight + 8, 320)
        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            ScrollIndicator.vertical: ScrollIndicator {}
            model: control.popup.visible ? control.delegateModel : null
            currentIndex: control.highlightedIndex
        }
        background: Rectangle {
            radius: 8
            color: app.palette.bg
            border.color: app.palette.border
        }
    }
}
