import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

Popup {
    id: pop
    width: 360
    padding: 16
    focus: true
    background: Card { radius: 10 }

    function modelRow(id) {
        for (var i = 0; i < app.models.count; i++) { var r = app.models.get(i); if (r.id === id) return r }
        return {}
    }

    ColumnLayout {
        width: parent.width
        spacing: 12

        // Model segmented control
        RowLayout {
            Layout.fillWidth: true
            spacing: 0
            Repeater {
                model: [["nara-mini-v1", qsTr("Nara Mini"), qsTr("fast · Burmese only")], ["howard-0.6b", qsTr("Howard"), qsTr("natural · Burmese + English")]]
                delegate: AbstractButton {
                    id: seg
                    required property var modelData
                    required property int index
                    property var row: pop.modelRow(modelData[0])
                    Layout.fillWidth: true
                    implicitHeight: 58
                    checked: app.modelId === modelData[0]
                    Accessible.name: modelData[1] + ", " + modelData[2]
                    Accessible.role: Accessible.RadioButton
                    onClicked: row.installed ? app.setModel(modelData[0]) : app.downloadModel(modelData[0], "", [])
                    background: Rectangle {
                        radius: 6
                        color: seg.checked ? app.palette.accent : seg.hovered ? app.palette.surface2 : app.palette.bg
                        border.color: app.palette.border
                    }
                    contentItem: ColumnLayout {
                        spacing: 0
                        Label2 { Layout.alignment: Qt.AlignHCenter; text: seg.modelData[1]; font.weight: Font.DemiBold; color: seg.checked ? app.palette.accentText : app.palette.text }
                        Label2 {
                            Layout.alignment: Qt.AlignHCenter
                            font.pixelSize: 11
                            color: seg.checked ? app.palette.accentText : app.palette.textMuted
                            text: seg.row.downloading ? Math.round(seg.row.progress * 100) + "%"
                                  : seg.row.installed ? seg.modelData[2] : qsTr("Download (%1)").arg(seg.row.sizeText)
                        }
                    }
                }
            }
        }
        Label2 { visible: app.modelState === "loading"; text: app.modelMessage; color: app.palette.textMuted; font.pixelSize: 12 }

        Label2 { text: qsTr("Voice"); color: app.palette.textMuted; font.pixelSize: 11 }
        ListView {
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(220, contentHeight)
            clip: true
            model: app.voices
            delegate: ItemDelegate {
                id: vrow
                required property string id
                required property string name
                required property bool user
                width: ListView.view.width
                highlighted: app.voiceId === id
                onClicked: app.setVoice(id)
                Accessible.name: name
                contentItem: RowLayout {
                    Rectangle {
                        width: 28; height: 28; radius: 14; color: app.palette.surface2
                        Text { anchors.centerIn: parent; text: vrow.name.charAt(0); color: app.palette.text }
                    }
                    Label2 { Layout.fillWidth: true; text: vrow.name + (app.voiceId === vrow.id ? "  ✓" : "") }
                    IconButton { glyph: "▶"; size: 28; label: qsTr("Preview %1").arg(vrow.name); onClicked: app.previewVoice(vrow.id) }
                    IconButton { visible: vrow.user; glyph: "✕"; size: 28; label: qsTr("Remove voice"); onClicked: app.removeUserVoice(vrow.id) }
                }
            }
        }
        Label2 { visible: app.voices.count === 0; text: qsTr("Download the model to choose a voice."); color: app.palette.textMuted }

        RowLayout {
            visible: app.modelId === "howard-0.6b"
            PillButton { text: qsTr("Add my voice…"); onClicked: addVoice.open() }
        }

        RowLayout {
            Label2 { text: qsTr("Speed"); Layout.preferredWidth: 80 }
            Slider { Layout.fillWidth: true; from: 0.5; to: 3; stepSize: 0.05; value: app.speed; onMoved: app.setSpeed(value); Accessible.name: qsTr("Speed") }
            Label2 { text: app.speed.toFixed(2) + "×"; Layout.preferredWidth: 44 }
        }
        RowLayout {
            Label2 { text: qsTr("Paragraph pause"); Layout.preferredWidth: 110 }
            Repeater {
                model: [["short", qsTr("Short")], ["normal", qsTr("Normal")], ["long", qsTr("Long")]]
                IconButton { required property var modelData; label: modelData[1]; checkedLook: app.prefs.paragraph_pause === modelData[0]; onClicked: app.setSetting("paragraph_pause", modelData[0]) }
            }
        }
        RowLayout {
            visible: app.modelId === "nara-mini-v1"
            Label2 { text: qsTr("English words"); Layout.preferredWidth: 110 }
            IconButton { label: qsTr("Skip"); checkedLook: app.englishWords === "skip"; onClicked: app.setEnglishWords("skip") }
            IconButton { label: qsTr("Spell letters"); checkedLook: app.englishWords === "spell"; onClicked: app.setEnglishWords("spell") }
        }
        PillButton { text: qsTr("Voices & Models…"); onClicked: { pop.close(); win.openSettings(1) } }
    }

    Dialog {
        id: addVoice
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: qsTr("Add my voice")
        width: 420
        ColumnLayout {
            width: parent.width
            spacing: 10
            Label2 { Layout.fillWidth: true; text: qsTr("Use 5–15 seconds of clear speech. Only clone a voice with the speaker's permission."); color: app.palette.textMuted }
            TextField { id: voiceName; Layout.fillWidth: true; placeholderText: qsTr("Voice name"); text: qsTr("My voice") }
            RowLayout {
                PillButton { text: qsTr("Record 10 s"); onClicked: { app.addUserVoice("__record__", voiceName.text); addVoice.close() } }
                PillButton { text: qsTr("Choose a file…"); primary: true; onClicked: clipDialog.open() }
            }
        }
        standardButtons: Dialog.Cancel
        FileDialog {
            id: clipDialog
            nameFilters: [qsTr("Audio (*.wav *.mp3 *.flac *.ogg *.m4a)")]
            onAccepted: { app.addUserVoice(selectedFile.toString(), voiceName.text); addVoice.close() }
        }
    }
}
