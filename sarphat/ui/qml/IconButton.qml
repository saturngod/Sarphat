import QtQuick
import QtQuick.Controls

// Lucide icon button with accessible name, hover and focus ring.
// With `iconName` only, `label` is the tooltip; with `showLabel`, it is drawn beside the icon;
// with no `iconName`, the label is the button's text.
AbstractButton {
    id: control
    property string iconName: ""
    property string label: ""
    property bool showLabel: false
    property int size: 34
    property int iconSize: 16
    property bool accent: false
    property bool checkedLook: false
    property color fg: accent ? app.palette.accentText : app.palette.text
    readonly property bool textShown: label.length > 0 && (showLabel || !iconName)
    implicitWidth: textShown ? row.implicitWidth + 20 : size
    implicitHeight: size
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    Accessible.name: label || iconName
    Accessible.role: Accessible.Button
    ToolTip.visible: hovered && label.length > 0 && iconName.length > 0 && !showLabel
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
    contentItem: Item {
        Row {
            id: row
            anchors.centerIn: parent
            spacing: 6
            Icon {
                visible: control.iconName.length > 0
                anchors.verticalCenter: parent.verticalCenter
                iconName: control.iconName
                size: control.iconSize
                color: control.enabled ? control.fg : app.palette.textMuted
            }
            Text {
                visible: control.textShown
                anchors.verticalCenter: parent.verticalCenter
                text: control.label
                color: control.enabled ? control.fg : app.palette.textMuted
                font.pixelSize: 13
            }
        }
    }
}
