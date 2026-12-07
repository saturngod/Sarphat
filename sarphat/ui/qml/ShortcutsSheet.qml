import QtQuick
import QtQuick.Controls

Dialog {
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: 460
    height: 460
    modal: true
    title: qsTr("Keyboard shortcuts")
    background: Rectangle { radius: 16; color: app.palette.bg; border.color: app.palette.border }
    ShortcutsList { anchors.fill: parent }
    standardButtons: Dialog.Close
}
