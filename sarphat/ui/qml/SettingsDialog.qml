import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

Dialog {
    id: dlg
    property alias tab: tabs.currentIndex
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(760, parent.width - 40)
    height: Math.min(640, parent.height - 40)
    modal: true
    padding: 0
    background: Rectangle { radius: 16; color: app.palette.bg; border.color: app.palette.border }

    RowLayout {
        anchors.fill: parent
        spacing: 0
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: 180
            color: app.palette.surface
            radius: 16
            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                spacing: 2
                Label2 { text: qsTr("Settings"); font.pixelSize: 18; font.weight: Font.DemiBold; Layout.bottomMargin: 8 }
                Repeater {
                    id: tabs
                    property int currentIndex: 0
                    model: [qsTr("General"), qsTr("Voices & Models"), qsTr("Export"), qsTr("Shortcuts"), qsTr("About")]
                    delegate: IconButton {
                        required property int index
                        required property string modelData
                        Layout.fillWidth: true
                        label: modelData
                        checkedLook: tabs.currentIndex === index
                        onClicked: tabs.currentIndex = index
                    }
                }
                Item { Layout.fillHeight: true }
                PillButton { text: qsTr("Done"); Layout.fillWidth: true; onClicked: dlg.close() }
            }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 20
            currentIndex: tabs.currentIndex

            // ---- General ----
            ColumnLayout {
                spacing: 12
                Label2 { text: qsTr("Language"); color: app.palette.textMuted; font.pixelSize: 11 }
                ComboBox {
                    model: [qsTr("Follow system"), "English", "မြန်မာ"]
                    currentIndex: ["", "en", "my"].indexOf(app.prefs.ui_language)
                    onActivated: (i) => app.setSetting("ui_language", ["", "en", "my"][i])
                    Accessible.name: qsTr("Language")
                }
                Label2 { text: qsTr("Theme"); color: app.palette.textMuted; font.pixelSize: 11 }
                ComboBox {
                    model: [qsTr("Follow system"), qsTr("Light"), qsTr("Paper"), qsTr("Dusk"), qsTr("Night"), qsTr("Black")]
                    currentIndex: ["auto", "light", "paper", "dusk", "night", "black"].indexOf(app.prefs.theme)
                    onActivated: (i) => app.setSetting("theme", ["auto", "light", "paper", "dusk", "night", "black"][i])
                }
                CheckBox { text: qsTr("Keep playing after closing the window (tray)"); checked: app.prefs.background_listening; onToggled: app.setSetting("background_listening", checked) }
                CheckBox { text: qsTr("Follow along while listening"); checked: app.prefs.follow_along; onToggled: app.setSetting("follow_along", checked) }
                Item { Layout.fillHeight: true }
            }

            // ---- Voices & Models ----
            ScrollView {
                id: modelsScroll
                contentWidth: availableWidth
                clip: true
                ColumnLayout {
                    width: modelsScroll.availableWidth
                    spacing: 14
                    Repeater {
                        model: app.models
                        delegate: ModelCard {
                            required property var model
                            Layout.fillWidth: true
                            row: model
                        }
                    }
                    RowLayout {
                        Label2 { text: qsTr("Disk used by models: %1").arg(app.diskUsageText); color: app.palette.textMuted }
                        Item { Layout.fillWidth: true }
                        PillButton { text: qsTr("Open models folder"); onClicked: app.openModelsFolder() }
                    }
                }
            }

            // ---- Export ----
            ColumnLayout {
                spacing: 12
                Label2 { text: qsTr("Default quality"); color: app.palette.textMuted; font.pixelSize: 11 }
                RowLayout {
                    Repeater {
                        model: [64, 96, 128]
                        IconButton { required property int modelData; label: modelData + " kbps"; checkedLook: app.prefs.bitrate === modelData; onClicked: app.setSetting("bitrate", modelData) }
                    }
                }
                Label2 { text: qsTr("While the reader is playing, exports"); color: app.palette.textMuted; font.pixelSize: 11 }
                RowLayout {
                    IconButton { label: qsTr("Pause"); checkedLook: app.prefs.export_while_playing === "pause"; onClicked: app.setSetting("export_while_playing", "pause") }
                    IconButton { label: qsTr("Slow down"); checkedLook: app.prefs.export_while_playing === "slow"; onClicked: app.setSetting("export_while_playing", "slow") }
                }
                Label2 { text: qsTr("Export folder"); color: app.palette.textMuted; font.pixelSize: 11 }
                RowLayout {
                    Label2 { Layout.fillWidth: true; text: app.prefs.export_folder || qsTr("Music folder (default)"); elide: Text.ElideMiddle; maximumLineCount: 1 }
                    PillButton { text: qsTr("Choose…"); onClicked: exportFolder.open() }
                }
                FolderDialog { id: exportFolder; onAccepted: app.setSetting("export_folder", decodeURIComponent(selectedFolder.toString().replace("file://", ""))) }
                Item { Layout.fillHeight: true }
            }

            // ---- Shortcuts ----
            ShortcutsList {}

            // ---- About ----
            ScrollView {
                id: aboutScroll
                contentWidth: availableWidth
                ColumnLayout {
                    width: aboutScroll.availableWidth
                    spacing: 10
                    Image { source: app.assetsUrl + "/icon.png"; sourceSize.width: 72; sourceSize.height: 72 }
                    Label2 { text: "Sarphat " + app.appVersion; font.pixelSize: 18; font.weight: Font.DemiBold }
                    Label2 { Layout.fillWidth: true; text: qsTr("Reads EPUB books aloud in Burmese and exports MP3 audiobooks.") }
                    Label2 { text: qsTr("Models"); color: app.palette.textMuted; font.pixelSize: 11 }
                    Label2 { Layout.fillWidth: true; text: app.attributions }
                    Label2 { Layout.fillWidth: true; color: app.palette.textMuted; font.pixelSize: 12
                        text: qsTr("Bundled fonts: Padauk (SIL) and Noto Sans Myanmar (Google), SIL Open Font License. MP3 encoding: LAME (LGPL) via lameenc. Nara Mini's Burmese text frontend is included under Apache 2.0 with its NOTICE.") }
                }
            }
        }
    }
}
