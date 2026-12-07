import QtQuick
import QtQuick.Controls

// Slider in the app's style: thin track, accent fill, small round handle.
Slider {
    id: control
    hoverEnabled: true
    implicitHeight: 24
    leftPadding: 0
    rightPadding: 0
    background: Rectangle {
        x: control.leftPadding
        y: control.topPadding + control.availableHeight / 2 - height / 2
        width: control.availableWidth
        height: 4
        radius: 2
        color: app.palette.surface2
        Rectangle {
            width: control.visualPosition * parent.width
            height: parent.height
            radius: 2
            color: app.palette.accent
        }
    }
    handle: Rectangle {
        x: control.leftPadding + control.visualPosition * (control.availableWidth - width)
        y: control.topPadding + control.availableHeight / 2 - height / 2
        width: 16
        height: 16
        radius: 8
        color: "#FFFFFF"
        border.width: control.visualFocus ? 2 : 1
        border.color: control.visualFocus || control.pressed ? app.palette.accent : app.palette.border
        scale: control.pressed ? 1.15 : control.hovered ? 1.08 : 1
        Behavior on scale { NumberAnimation { duration: 100 } }
    }
}
