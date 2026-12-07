import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

Dialog {
    id: sheet
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: 520
    modal: true
    padding: 24
    title: qsTr("Export audiobook")
    background: Rectangle { radius: 16; color: app.palette.bg; border.color: app.palette.border }

    property string scope: "chapter"
    property string output: app.prefs.export_output || "per_chapter"
    property int bitrate: app.prefs.bitrate || 64
    property string folder: app.prefs.export_folder
    property var est: ({})

    function refresh() { est = app.exportEstimate(scope, fromBox.currentIndex, toBox.currentIndex) }
    onOpened: { fromBox.currentIndex = app.chapterIndex; toBox.currentIndex = app.chapterCount - 1; refresh() }
    onScopeChanged: refresh()

    FolderDialog {
        id: folderDialog
        onAccepted: sheet.folder = selectedFolder.toString()
    }

    ColumnLayout {
        width: parent.width
        spacing: 14

        Label2 { text: qsTr("What"); color: app.palette.textMuted; font.pixelSize: 11 }
        RowLayout {
            Repeater {
                model: [["chapter", qsTr("This chapter")], ["book", qsTr("Whole book")], ["range", qsTr("Chapters…")]]
                IconButton { required property var modelData; label: modelData[1]; checkedLook: sheet.scope === modelData[0]; onClicked: sheet.scope = modelData[0] }
            }
        }
        RowLayout {
            visible: sheet.scope === "range"
            Label2 { text: qsTr("From") }
            ComboBox { id: fromBox; Layout.fillWidth: true; model: app.chapters; textRole: "title"; onActivated: sheet.refresh() }
            Label2 { text: qsTr("to") }
            ComboBox { id: toBox; Layout.fillWidth: true; model: app.chapters; textRole: "title"; onActivated: sheet.refresh() }
        }

        Label2 { text: qsTr("Output"); color: app.palette.textMuted; font.pixelSize: 11; visible: sheet.scope !== "chapter" }
        ColumnLayout {
            visible: sheet.scope !== "chapter"
            RadioButton { text: qsTr("One MP3 per chapter (folder)"); checked: sheet.output === "per_chapter"; onClicked: sheet.output = "per_chapter" }
            RadioButton { text: qsTr("One MP3 with chapter markers"); checked: sheet.output === "single"; onClicked: sheet.output = "single" }
            RadioButton { text: qsTr("Both"); checked: sheet.output === "both"; onClicked: sheet.output = "both" }
        }

        RowLayout {
            Label2 { text: qsTr("Quality"); Layout.preferredWidth: 80 }
            Repeater {
                model: [64, 96, 128]
                IconButton { required property int modelData; label: modelData + " kbps"; checkedLook: sheet.bitrate === modelData; onClicked: { sheet.bitrate = modelData; app.setSetting("bitrate", modelData); sheet.refresh() } }
            }
        }
        RowLayout {
            Label2 { text: qsTr("Voice"); Layout.preferredWidth: 80 }
            Label2 { Layout.fillWidth: true; text: app.modelName + " · " + app.voiceName }
            PillButton { text: qsTr("Change…"); onClicked: { sheet.close(); reader.openVoice() } }
        }
        RowLayout {
            Label2 { text: qsTr("Folder"); Layout.preferredWidth: 80 }
            Label2 { Layout.fillWidth: true; text: sheet.folder ? decodeURIComponent(sheet.folder.replace("file://", "")) : qsTr("Music folder (default)"); elide: Text.ElideMiddle; maximumLineCount: 1 }
            PillButton { text: qsTr("Choose…"); onClicked: folderDialog.open() }
        }

        Card {
            Layout.fillWidth: true
            implicitHeight: estText.implicitHeight + 20
            Label2 { id: estText; anchors.fill: parent; anchors.margins: 10; text: sheet.est.text || ""; color: app.palette.textMuted }
        }

        RowLayout {
            Layout.alignment: Qt.AlignRight
            PillButton { text: qsTr("Cancel"); onClicked: sheet.close() }
            PillButton {
                text: qsTr("Start export")
                primary: true
                onClicked: {
                    app.startExport(sheet.scope, fromBox.currentIndex, toBox.currentIndex,
                                    sheet.scope === "chapter" ? "per_chapter" : sheet.output, sheet.bitrate, sheet.folder)
                    sheet.close()
                }
            }
        }
    }
}
