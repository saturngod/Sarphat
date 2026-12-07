import QtQuick
import QtQuick.Layouts

// Rounded bordered group of SettingsRows, with an optional caption above.
ColumnLayout {
    id: group
    property string caption: ""
    default property alias rows: box.data
    Layout.fillWidth: true
    spacing: 8
    Text {
        visible: group.caption.length > 0
        text: group.caption
        color: app.palette.textMuted
        font.pixelSize: 11
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.6
    }
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: box.implicitHeight
        radius: 12
        color: app.palette.bg
        border.color: app.palette.border
        ColumnLayout { id: box; anchors.left: parent.left; anchors.right: parent.right; spacing: 0 }
    }
}
