import QtQuick
import QtQuick.Controls

Button {
    id: control
    property bool primary: false
    property bool danger: false
    hoverEnabled: true
    implicitHeight: 34
    padding: 14
    font.pixelSize: 13
    Accessible.name: text
    contentItem: Text {
        text: control.text
        font: control.font
        color: control.primary ? app.palette.accentText : control.danger ? app.palette.danger : app.palette.text
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        opacity: control.enabled ? 1 : 0.5
    }
    background: Rectangle {
        radius: 6
        color: control.primary ? (control.pressed ? Qt.darker(app.palette.accent, 1.2) : control.hovered ? Qt.lighter(app.palette.accent, 1.1) : app.palette.accent)
             : control.pressed ? app.palette.surface2 : control.hovered ? app.palette.surface : "transparent"
        border.width: control.primary ? 0 : 1
        border.color: control.visualFocus ? app.palette.accent : app.palette.border
        Behavior on color { ColorAnimation { duration: 150 } }
    }
}
