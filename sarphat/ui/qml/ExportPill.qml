import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Export status in the top bar: circular % + count; menu: Pause · Cancel · Show folder.
AbstractButton {
    id: pill
    implicitHeight: 32
    implicitWidth: row.implicitWidth + 18
    hoverEnabled: true
    Accessible.name: qsTr("Export status: %1").arg(app.exportText)
    onClicked: menu.popup()
    background: Rectangle { radius: 16; color: pill.hovered ? app.palette.surface2 : app.palette.surface; border.color: app.palette.border }
    contentItem: RowLayout {
        id: row
        spacing: 6
        ProgressRing { value: app.exportProgress; width: 22; height: 22; scale: 0.85 }
        Label2 { text: app.exportActive ? Math.round(app.exportProgress * 100) + "% · " + app.exportText : app.exportText; font.pixelSize: 12; maximumLineCount: 1 }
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
