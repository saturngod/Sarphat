import QtQuick
import QtQuick.Controls

// Text-glyph icon button with accessible name, hover and focus ring.
AbstractButton {
    id: control
    property string glyph: ""
    property string label: ""
    property int size: 34
    property int glyphSize: 16
    property bool accent: false
    property bool checkedLook: false
    property color fg: accent ? app.palette.accentText : app.palette.text
    implicitWidth: label && !glyph ? textItem.implicitWidth + 20 : size
    implicitHeight: size
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    Accessible.name: label || glyph
    Accessible.role: Accessible.Button
    ToolTip.visible: hovered && label.length > 0 && glyph.length > 0
    ToolTip.text: label
    ToolTip.delay: 600

    background: Rectangle {
        radius: control.accent ? height / 2 : 6
        color: control.accent ? (control.pressed ? Qt.darker(app.palette.accent, 1.2) : app.palette.accent)
             : control.checkedLook ? app.palette.surface2
             : control.pressed ? app.palette.surface2 : control.hovered ? app.palette.surface : "transparent"
        border.width: control.visualFocus ? 2 : 0
        border.color: app.palette.accent
        Behavior on color { ColorAnimation { duration: 150 } }
    }
    contentItem: Text {
        id: textItem
        text: control.glyph || control.label
        color: control.enabled ? control.fg : app.palette.textMuted
        font.pixelSize: control.glyph ? control.glyphSize : 13
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
    }
}
