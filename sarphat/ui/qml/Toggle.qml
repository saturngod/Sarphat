import QtQuick
import QtQuick.Controls

// On/off switch in the accent colour.
Switch {
    id: control
    hoverEnabled: true
    padding: 0
    spacing: 0
    implicitWidth: 36
    implicitHeight: 20
    Accessible.name: text
    indicator: Rectangle {
        implicitWidth: 36
        implicitHeight: 20
        x: control.leftPadding
        y: (control.height - height) / 2
        radius: 10
        color: control.checked ? app.palette.accent : app.palette.surface2
        border.width: control.visualFocus ? 2 : (control.checked ? 0 : 1)
        border.color: control.visualFocus ? app.palette.accent : app.palette.border
        Behavior on color { ColorAnimation { duration: 120 } }
        Rectangle {
            width: 16; height: 16; radius: 8
            y: 2
            x: control.checked ? parent.width - width - 2 : 2
            color: "#FFFFFF"
            border.color: Qt.rgba(0, 0, 0, 0.08)
            Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        }
    }
    contentItem: Item {}
}
