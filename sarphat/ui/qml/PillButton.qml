import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Text button. `primary` = filled accent, `flat` = no border until hovered,
// `danger` = red text, `small` = compact 30px height.
Button {
    id: control
    property bool primary: false
    property bool danger: false
    property bool small: false
    property string iconName: ""
    hoverEnabled: true
    implicitHeight: small ? 30 : 36
    leftPadding: small ? 12 : 16
    rightPadding: small ? 12 : 16
    topPadding: 0
    bottomPadding: 0
    font.pixelSize: 13
    font.weight: Font.Medium
    Accessible.name: text
    readonly property color fg: primary ? app.palette.accentText : danger ? app.palette.danger : app.palette.text
    contentItem: RowLayout {
        spacing: 6
        opacity: control.enabled ? 1 : 0.45
        Item { Layout.fillWidth: true }
        Icon {
            Layout.alignment: Qt.AlignVCenter
            visible: control.iconName.length > 0
            iconName: control.iconName
            size: control.small ? 14 : 15
            color: control.fg
        }
        // Full label width, measured apart from the Text: once a Text is elided its
        // own implicitWidth can shrink, which would keep the label stuck elided.
        TextMetrics { id: labelMetrics; font: control.font; text: control.text }
        Text {
            Layout.fillWidth: true
            Layout.preferredWidth: Math.ceil(labelMetrics.advanceWidth)
            Layout.maximumWidth: Math.ceil(labelMetrics.advanceWidth)
            Layout.fillHeight: true
            visible: control.text.length > 0
            text: control.text
            font: control.font
            color: control.fg
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
        }
        Item { Layout.fillWidth: true }
    }
    background: Rectangle {
        radius: 8
        color: control.primary ? (control.pressed ? Qt.darker(app.palette.accent, 1.2) : control.hovered ? Qt.lighter(app.palette.accent, 1.1) : app.palette.accent)
             : control.pressed ? app.palette.surface2 : control.hovered ? app.palette.surface : (control.flat ? "transparent" : app.palette.bg)
        border.width: control.visualFocus ? 2 : (control.primary || control.flat ? 0 : 1)
        border.color: control.visualFocus ? app.palette.accent : app.palette.border
        Behavior on color { ColorAnimation { duration: 120 } }
    }
}
