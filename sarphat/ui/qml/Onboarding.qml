import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

// First run: Welcome → choose a voice model (download + sample) → add your first book. Skippable.
Dialog {
    id: dlg
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(720, parent.width - 40)
    height: Math.min(560, parent.height - 40)
    modal: true
    closePolicy: Popup.NoAutoClose
    padding: 28
    background: Rectangle { radius: 16; color: app.palette.bg; border.color: app.palette.border }
    property int step: 0
    onClosed: if (!app.prefs.onboarded) app.finishOnboarding()
    // Finished elsewhere (e.g. tray, CLI flag): close the sheet too.
    Connections {
        target: app
        function onSettingsChanged() { if (app.prefs.onboarded && dlg.opened) dlg.close() }
    }

    function modelRow(id) {
        for (var i = 0; i < app.models.count; i++) { var r = app.models.get(i); if (r.id === id) return r }
        return {}
    }

    FileDialog {
        id: addDialog
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("EPUB books (*.epub)")]
        onAccepted: { app.importBooks(selectedFiles); dlg.close() }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 16

        RowLayout {
            Layout.fillWidth: true
            Repeater {
                model: 3
                Rectangle { required property int index; width: 28; height: 4; radius: 2; color: index <= dlg.step ? app.palette.accent : app.palette.surface2 }
            }
            Item { Layout.fillWidth: true }
            PillButton { text: qsTr("Skip"); onClicked: dlg.close() }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: dlg.step

            // 1. Welcome
            ColumnLayout {
                spacing: 14
                Image { source: app.assetsUrl + "/icon.png"; sourceSize.width: 96; sourceSize.height: 96; Layout.alignment: Qt.AlignHCenter }
                Label2 { Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter; text: qsTr("Welcome to Sarphat"); font.pixelSize: 26; font.weight: Font.DemiBold }
                Label2 { Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter; text: qsTr("Read your EPUB books and listen to them in Burmese. The sentence being read is highlighted on the page, and you can export chapters or whole books as MP3 audiobooks."); color: app.palette.textMuted; font.pixelSize: 15 }
                Label2 { Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter; text: "စာအုပ်များကို မြန်မာလို အသံထွက်ဖတ်ပေးပါသည်။"; font.pixelSize: 17 }
                Item { Layout.fillHeight: true }
            }

            // 2. Choose a voice model
            ColumnLayout {
                spacing: 12
                Label2 { text: qsTr("Choose a voice model"); font.pixelSize: 22; font.weight: Font.DemiBold }
                Label2 { Layout.fillWidth: true; text: qsTr("Models are downloaded once and run on this computer. You can add the other one later."); color: app.palette.textMuted }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 14
                    Repeater {
                        model: ["nara-mini-v1", "howard-0.6b"]
                        delegate: Card {
                            id: c
                            required property string modelData
                            property var row: dlg.modelRow(modelData)
                            Layout.fillWidth: true
                            implicitHeight: 230
                            border.color: app.modelId === modelData ? app.palette.accent : app.palette.border
                            border.width: app.modelId === modelData ? 2 : 1
                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 14
                                spacing: 6
                                RowLayout {
                                    Label2 { text: c.row.name; font.pixelSize: 17; font.weight: Font.DemiBold }
                                    Rectangle {
                                        visible: app.recommendedModel === c.modelData
                                        radius: 8; color: app.palette.accent
                                        implicitWidth: rec.implicitWidth + 12; implicitHeight: rec.implicitHeight + 4
                                        Text { id: rec; anchors.centerIn: parent; text: qsTr("Recommended"); color: app.palette.accentText; font.pixelSize: 10 }
                                    }
                                }
                                Label2 { Layout.fillWidth: true; text: c.row.description; color: app.palette.textMuted }
                                Label2 { text: qsTr("Download: %1").arg(c.row.sizeText); color: app.palette.textMuted; font.pixelSize: 12 }
                                Label2 { visible: !c.row.available; Layout.fillWidth: true; text: c.row.reason; color: app.palette.warning; font.pixelSize: 12 }
                                Item { Layout.fillHeight: true }
                                ProgressBar { visible: c.row.downloading; Layout.fillWidth: true; value: c.row.progress }
                                Label2 { visible: c.row.downloading; text: c.row.progressText; font.pixelSize: 11; color: app.palette.textMuted; elide: Text.ElideRight; maximumLineCount: 1; Layout.fillWidth: true }
                                RowLayout {
                                    PillButton { text: qsTr("Listen"); iconName: "play"; onClicked: app.playSample(c.modelData) }
                                    PillButton {
                                        primary: true
                                        enabled: c.row.available && !c.row.downloading
                                        iconName: c.row.installed && app.modelId === c.modelData ? "check" : ""
                                        text: c.row.installed ? (app.modelId === c.modelData ? qsTr("Selected") : qsTr("Use this")) : qsTr("Download & use")
                                        onClicked: {
                                            app.setOnboardingModel(c.modelData)
                                            if (!c.row.installed) app.downloadModel(c.modelData, "", [])
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Label2 { Layout.fillWidth: true; text: qsTr("The download continues in the background while you add books."); color: app.palette.textMuted; font.pixelSize: 12 }
            }

            // 3. Add your first book
            ColumnLayout {
                spacing: 14
                Label2 { text: qsTr("Add your first book"); font.pixelSize: 22; font.weight: Font.DemiBold }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    radius: 12
                    color: app.palette.surface
                    border.color: drop.containsDrag ? app.palette.accent : app.palette.border
                    border.width: 2
                    DropArea { id: drop; anchors.fill: parent; onDropped: (d) => { app.importBooks(d.urls); dlg.close() } }
                    ColumnLayout {
                        anchors.centerIn: parent
                        Icon { Layout.alignment: Qt.AlignHCenter; iconName: "library"; size: 56; color: app.palette.textMuted }
                        Label2 { Layout.alignment: Qt.AlignHCenter; text: qsTr("Drop an EPUB here"); font.pixelSize: 17 }
                        PillButton { Layout.alignment: Qt.AlignHCenter; text: qsTr("Add books"); iconName: "plus"; primary: true; onClicked: addDialog.open() }
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            PillButton { visible: dlg.step > 0; text: qsTr("Back"); onClicked: dlg.step-- }
            Item { Layout.fillWidth: true }
            PillButton { text: dlg.step < 2 ? qsTr("Continue") : qsTr("Done"); primary: true; onClicked: dlg.step < 2 ? dlg.step++ : dlg.close() }
        }
    }
}
