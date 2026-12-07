import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// One card per model: name + status, description, specs, voice/quality chips,
// and actions (Sample · Delete on the left, Download · Set as default on the right).
Rectangle {
    id: card
    required property var row
    property var chosen: []
    readonly property color accent: app.palette.accent
    // Something selected that isn't on disk yet (or the model itself is missing).
    readonly property bool needsDownload: !row.installed
        || chosen.some(function (g) { return row.installedGroups.indexOf(g) < 0 })

    implicitHeight: col.implicitHeight + 40
    radius: 12
    color: app.palette.bg
    border.color: row.active ? app.palette.accent : app.palette.border
    border.width: row.active ? 1.5 : 1

    Component.onCompleted: chosen = row.groupMode === "one" ? [app.prefs.howard_quant]
        : (!row.installed && row.groups.length ? [row.groups[0].id] : [])

    ColumnLayout {
        id: col
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 20
        spacing: 0

        // ---- Header ----
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Text {
                text: card.row.name
                color: app.palette.text
                font.pixelSize: 16
                font.weight: Font.DemiBold
            }
            Rectangle {
                visible: card.row.active
                Layout.alignment: Qt.AlignVCenter
                implicitWidth: badge.implicitWidth + 14
                implicitHeight: 20
                radius: 10
                color: Qt.rgba(card.accent.r, card.accent.g, card.accent.b, 0.12)
                Text {
                    id: badge
                    anchors.centerIn: parent
                    text: qsTr("Default")
                    color: app.palette.accent
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                }
            }
            Item { Layout.fillWidth: true }
            Rectangle {
                Layout.alignment: Qt.AlignVCenter
                implicitWidth: 6; implicitHeight: 6; radius: 3
                color: card.row.downloading ? app.palette.warning : card.row.installed ? app.palette.success : app.palette.border
            }
            Text {
                text: card.row.downloading ? qsTr("Downloading")
                    : card.row.installed ? qsTr("Installed · %1").arg(card.row.diskText) : card.row.sizeText
                color: app.palette.textMuted
                font.pixelSize: 12
            }
        }

        Label2 {
            Layout.fillWidth: true
            Layout.topMargin: 4
            text: card.row.description
            color: app.palette.textMuted
        }

        // ---- Specs ----
        Flow {
            Layout.fillWidth: true
            Layout.topMargin: 14
            spacing: 6
            Repeater {
                model: [
                    [qsTr("Languages"), card.row.languages],
                    [qsTr("Speed"), card.row.measured || card.row.speedClass],
                    [qsTr("License"), card.row.license],
                    [qsTr("Backend"), card.row.backend]
                ]
                delegate: Rectangle {
                    required property var modelData
                    implicitWidth: spec.implicitWidth + 16
                    implicitHeight: 24
                    radius: 6
                    color: app.palette.surface
                    Text {
                        id: spec
                        anchors.centerIn: parent
                        textFormat: Text.StyledText
                        text: "<font color='" + app.palette.textMuted + "'>" + modelData[0] + "</font>&nbsp;&nbsp;" + modelData[1]
                        color: app.palette.text
                        font.pixelSize: 12
                    }
                }
            }
        }

        Label2 {
            visible: !card.row.available
            Layout.fillWidth: true
            Layout.topMargin: 10
            text: qsTr("Not available on this computer: %1").arg(card.row.reason)
            color: app.palette.warning
            font.pixelSize: 12
        }

        // ---- Voices / quality ----
        Text {
            visible: card.row.groups.length > 0
            Layout.topMargin: 18
            text: card.row.groupMode === "one" ? qsTr("Quality") : qsTr("Voices")
            color: app.palette.textMuted
            font.pixelSize: 11
            font.weight: Font.DemiBold
            font.capitalization: Font.AllUppercase
            font.letterSpacing: 0.6
        }
        Flow {
            Layout.fillWidth: true
            Layout.topMargin: 8
            spacing: 8
            visible: card.row.groups.length > 0
            Repeater {
                model: card.row.groups
                delegate: AbstractButton {
                    id: chip
                    required property var modelData
                    readonly property bool have: card.row.installedGroups.indexOf(modelData.id) >= 0
                    readonly property bool on: card.chosen.indexOf(modelData.id) >= 0 || have
                    readonly property string title: modelData.id === "Q8_0" ? qsTr("Q8_0 (better)")
                        : modelData.id === "Q4_K_M" ? qsTr("Q4_K_M (smaller)") : modelData.name
                    checkable: true
                    checked: on
                    hoverEnabled: true
                    implicitHeight: 32
                    implicitWidth: chipRow.implicitWidth + 24
                    Accessible.name: title + ", " + modelData.size + (have ? ", " + qsTr("installed") : "")
                    Accessible.role: Accessible.CheckBox
                    onToggled: {
                        var c = card.row.groupMode === "one" ? [] : card.chosen.slice()
                        var i = c.indexOf(modelData.id)
                        if (checked && i < 0) c.push(modelData.id)
                        if (!checked && i >= 0) c.splice(i, 1)
                        card.chosen = c
                        if (card.row.groupMode === "one" && checked) app.setSetting("howard_quant", modelData.id)
                    }
                    background: Rectangle {
                        radius: 16
                        color: chip.on ? Qt.rgba(card.accent.r, card.accent.g, card.accent.b, 0.10)
                             : chip.hovered ? app.palette.surface : app.palette.bg
                        border.width: chip.visualFocus ? 2 : 1
                        border.color: chip.on || chip.visualFocus ? app.palette.accent : app.palette.border
                    }
                    contentItem: Item {
                        Row {
                            id: chipRow
                            anchors.centerIn: parent
                            spacing: 6
                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: chip.on
                                iconName: "check"
                                size: 14
                                color: app.palette.accent
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: chip.title
                                color: chip.on ? app.palette.accent : app.palette.text
                                font.pixelSize: 13
                                font.weight: Font.Medium
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: chip.have ? qsTr("Installed") : chip.modelData.size
                                color: app.palette.textMuted
                                font.pixelSize: 12
                            }
                        }
                    }
                }
            }
        }

        // ---- Download progress ----
        ColumnLayout {
            visible: card.row.downloading
            Layout.fillWidth: true
            Layout.topMargin: 16
            spacing: 6
            ProgressBar { Layout.fillWidth: true; value: card.row.progress }
            Label2 { Layout.fillWidth: true; text: card.row.progressText; color: app.palette.textMuted; font.pixelSize: 11; elide: Text.ElideRight; maximumLineCount: 1 }
        }

        // ---- Actions ----
        Rectangle {
            Layout.fillWidth: true
            Layout.topMargin: 18
            implicitHeight: 1
            color: app.palette.border
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: 14
            spacing: 8
            PillButton { Layout.leftMargin: -12; small: true; flat: true; text: qsTr("Sample"); iconName: "play"; onClicked: app.playSample(card.row.id) }
            PillButton { small: true; flat: true; danger: true; visible: card.row.installed && !card.row.downloading; text: qsTr("Delete"); iconName: "trash-2"; onClicked: confirm.open() }
            Item { Layout.fillWidth: true }
            PillButton { small: true; visible: card.row.downloading; text: qsTr("Cancel"); onClicked: app.cancelDownload(card.row.id) }
            PillButton {
                small: true
                visible: !card.row.downloading && card.needsDownload
                enabled: card.row.available
                primary: !card.row.installed
                iconName: "download"
                text: card.row.installed ? qsTr("Download selected") : qsTr("Download")
                onClicked: app.downloadModel(card.row.id, card.row.backend, card.chosen)
            }
            PillButton { small: true; visible: card.row.installed && !card.row.active; primary: true; text: qsTr("Set as default"); onClicked: app.setModel(card.row.id) }
            Text {
                visible: card.row.active
                text: qsTr("Used for reading")
                color: app.palette.textMuted
                font.pixelSize: 12
            }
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
