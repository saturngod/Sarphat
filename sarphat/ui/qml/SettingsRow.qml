import QtQuick
import QtQuick.Layouts

// One row in a settings group: title (+ optional hint) on the left, control on the right.
// Put the control as the row's child; `divider` draws the line above it.
Item {
    id: row
    property string title: ""
    property string hint: ""
    property bool divider: true
    default property alias control: slot.data
    Layout.fillWidth: true
    implicitHeight: Math.max(56, labels.implicitHeight + 24)

    Rectangle { visible: row.divider; anchors.left: parent.left; anchors.right: parent.right; anchors.leftMargin: 16; height: 1; color: app.palette.border }
    ColumnLayout {
        id: labels
        anchors.left: parent.left
        anchors.right: slot.left
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        Text { Layout.fillWidth: true; text: row.title; color: app.palette.text; font.pixelSize: 13; font.weight: Font.Medium; wrapMode: Text.Wrap }
        Text { Layout.fillWidth: true; visible: row.hint.length > 0; text: row.hint; color: app.palette.textMuted; font.pixelSize: 12; wrapMode: Text.Wrap }
    }
    Item {
        id: slot
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        width: childrenRect.width
        height: childrenRect.height
    }
}
