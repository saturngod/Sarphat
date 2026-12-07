import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// One card per model: description, size, speed, license; Download / Cancel / Delete / Set as default.
Card {
    id: card
    required property var row
    property var chosen: []
    implicitHeight: col.implicitHeight + 32
    border.color: row.active ? app.palette.accent : app.palette.border
    border.width: row.active ? 2 : 1

    Component.onCompleted: chosen = row.groupMode === "one" ? [app.prefs.howard_quant] : (row.groups.length ? [row.groups[0].id] : [])

    ColumnLayout {
        id: col
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 16
        spacing: 8

        RowLayout {
            Layout.fillWidth: true
            Label2 { text: card.row.name; font.pixelSize: 18; font.weight: Font.DemiBold }
            Label2 { visible: card.row.active; text: qsTr("Default"); color: app.palette.accent; font.pixelSize: 11 }
            Item { Layout.fillWidth: true }
            Label2 { text: card.row.installed ? qsTr("Installed · %1").arg(card.row.diskText) : card.row.sizeText; color: app.palette.textMuted }
        }
        Label2 { Layout.fillWidth: true; text: card.row.description; color: app.palette.textMuted }
        Label2 {
            Layout.fillWidth: true
            font.pixelSize: 12
            color: app.palette.textMuted
            text: qsTr("Languages: %1 · Speed: %2 · License: %3 · Backend: %4")
                  .arg(card.row.languages).arg(card.row.measured || card.row.speedClass).arg(card.row.license).arg(card.row.backend)
        }
        Label2 { visible: !card.row.available; Layout.fillWidth: true; text: qsTr("Not available on this computer: %1").arg(card.row.reason); color: app.palette.warning }

        // Groups: Nara voices (any subset) / Howard GGUF quality (one)
        Flow {
            Layout.fillWidth: true
            spacing: 8
            visible: card.row.groups.length > 0
            Label2 { text: card.row.groupMode === "one" ? qsTr("Quality:") : qsTr("Voices:"); height: 28; verticalAlignment: Text.AlignVCenter }
            Repeater {
                model: card.row.groups
                delegate: CheckBox {
                    required property var modelData
                    property bool have: card.row.installedGroups.indexOf(modelData.id) >= 0
                    text: (modelData.id === "Q8_0" ? qsTr("Q8_0 (better)") : modelData.id === "Q4_K_M" ? qsTr("Q4_K_M (smaller)") : modelData.name)
                          + " · " + modelData.size + (have ? " ✓" : "")
                    checked: card.chosen.indexOf(modelData.id) >= 0 || have
                    onToggled: {
                        var c = card.row.groupMode === "one" ? [] : card.chosen.slice()
                        var i = c.indexOf(modelData.id)
                        if (checked && i < 0) c.push(modelData.id)
                        if (!checked && i >= 0) c.splice(i, 1)
                        card.chosen = c
                        if (card.row.groupMode === "one" && checked) app.setSetting("howard_quant", modelData.id)
                    }
                }
            }
        }

        ColumnLayout {
            visible: card.row.downloading
            Layout.fillWidth: true
            ProgressBar { Layout.fillWidth: true; value: card.row.progress }
            Label2 { Layout.fillWidth: true; text: card.row.progressText; color: app.palette.textMuted; font.pixelSize: 11; elide: Text.ElideRight; maximumLineCount: 1 }
        }

        RowLayout {
            spacing: 8
            PillButton {
                visible: !card.row.downloading
                enabled: card.row.available
                primary: !card.row.installed
                text: card.row.installed ? qsTr("Download selected") : qsTr("Download")
                onClicked: app.downloadModel(card.row.id, card.row.backend, card.chosen)
            }
            PillButton { visible: card.row.downloading; text: qsTr("Cancel"); onClicked: app.cancelDownload(card.row.id) }
            PillButton { visible: card.row.installed && !card.row.active; text: qsTr("Set as default"); primary: true; onClicked: app.setModel(card.row.id) }
            PillButton { visible: card.row.installed; danger: true; text: qsTr("Delete"); onClicked: confirm.open() }
            PillButton { text: qsTr("▶ Sample"); onClicked: app.playSample(card.row.id) }
        }
    }

    Dialog {
        id: confirm
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: qsTr("Delete %1?").arg(card.row.name)
        Label2 { width: 340; text: qsTr("The model files are removed from this computer. You can download them again later.") }
        standardButtons: Dialog.Cancel | Dialog.Ok
        onAccepted: app.deleteModel(card.row.id, card.row.backend, [])
    }
}
