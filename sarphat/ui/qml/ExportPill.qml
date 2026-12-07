import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Export status in the top bar: circular % + count; menu: Pause · Cancel · Show folder.
AbstractButton {
    id: pill
    implicitHeight: 34
    implicitWidth: row.implicitWidth + leftPadding + rightPadding
    leftPadding: 8
    rightPadding: 14
    hoverEnabled: true
    Accessible.name: qsTr("Export status: %1").arg(app.exportText)
    onClicked: menu.popup()
    background: Rectangle { radius: height / 2; color: pill.hovered ? app.palette.surface2 : app.palette.surface; border.color: app.palette.border }
    contentItem: RowLayout {
        id: row
        spacing: 8
        ProgressRing {
            onCover: false
            implicitWidth: 20; implicitHeight: 20
            value: app.exportActive ? app.exportProgress : 1
            Layout.alignment: Qt.AlignVCenter
        }
        // One line; long status (e.g. with time left) is elided, the tooltip has it all.
        Text {
            Layout.alignment: Qt.AlignVCenter
            Layout.maximumWidth: 300
            text: app.exportActive ? Math.round(app.exportProgress * 100) + "% · " + app.exportText : app.exportText
            color: app.palette.text
            font.pixelSize: 12
            font.features: { "tnum": 1 }
            wrapMode: Text.NoWrap
            elide: Text.ElideRight
        }
    }
    ToolTip.visible: hovered
    ToolTip.text: app.exportText
    Menu {
        id: menu
        MenuItem { text: app.exportPaused ? qsTr("Resume") : qsTr("Pause"); enabled: app.exportActive; onTriggered: app.pauseExport() }
        MenuItem { text: qsTr("Cancel"); enabled: app.exportActive; onTriggered: app.cancelExport() }
        MenuItem { text: qsTr("Show folder"); onTriggered: app.showExportFolder("") }
    }
}
