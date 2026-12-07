import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Export status in the top bar: circular % + count; menu: Pause · Cancel · Show folder · Dismiss.
AbstractButton {
    id: pill
    implicitHeight: 34
    implicitWidth: row.implicitWidth + leftPadding + rightPadding
    leftPadding: 8
    rightPadding: app.exportActive ? 14 : 8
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
        // Once the export is over (finished, failed or cancelled) the status can be closed.
        AbstractButton {
            id: closeBtn
            visible: !app.exportActive
            Layout.alignment: Qt.AlignVCenter
            Layout.leftMargin: -2
            implicitWidth: 18; implicitHeight: 18
            hoverEnabled: true
            Accessible.name: qsTr("Dismiss")
            onClicked: app.dismissExport()
            background: Rectangle { radius: width / 2; color: closeBtn.hovered ? app.palette.border : "transparent" }
            contentItem: Item {
                Icon { anchors.centerIn: parent; iconName: "x"; size: 12; color: app.palette.textMuted }
            }
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Dismiss")
        }
    }
    ToolTip.visible: hovered && !closeBtn.hovered
    ToolTip.text: app.exportText
    Menu {
        id: menu
        MenuItem { text: app.exportPaused ? qsTr("Resume") : qsTr("Pause"); enabled: app.exportActive; onTriggered: app.pauseExport() }
        MenuItem { text: qsTr("Cancel"); enabled: app.exportActive; onTriggered: app.cancelExport() }
        MenuItem { text: qsTr("Show folder"); onTriggered: app.showExportFolder("") }
        MenuItem { text: qsTr("Dismiss"); enabled: !app.exportActive; onTriggered: app.dismissExport() }
    }
}
