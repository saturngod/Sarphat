import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

Dialog {
    id: dlg
    property alias tab: tabs.currentIndex
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(840, parent.width - 48)
    height: Math.min(680, parent.height - 48)
    modal: true
    padding: 0
    background: Rectangle { radius: 16; color: app.palette.bg; border.color: app.palette.border }

    readonly property var pages: [
        { title: qsTr("General"), icon: "settings", sub: qsTr("Language, theme and playback behaviour.") },
        { title: qsTr("Voices & Models"), icon: "audio-lines", sub: qsTr("Download voices and choose the one used for reading.") },
        { title: qsTr("Export"), icon: "share", sub: qsTr("Audiobook quality and where files are saved.") },
        { title: qsTr("Shortcuts"), icon: "keyboard", sub: qsTr("Keyboard shortcuts in the reader.") },
        { title: qsTr("About"), icon: "info", sub: "" }
    ]

    RowLayout {
        anchors.fill: parent
        spacing: 0
        clip: true

        // ---- Sidebar ----
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: 210
            color: app.palette.surface
            radius: 16
            // Square off the right edge so only the dialog's outer corners are round.
            Rectangle { anchors.right: parent.right; anchors.top: parent.top; anchors.bottom: parent.bottom; width: 16; color: parent.color }
            Rectangle { anchors.right: parent.right; anchors.top: parent.top; anchors.bottom: parent.bottom; width: 1; color: app.palette.border }

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                anchors.topMargin: 20
                spacing: 2
                Text {
                    text: qsTr("Settings")
                    color: app.palette.text
                    font.pixelSize: 18
                    font.weight: Font.DemiBold
                    Layout.leftMargin: 10
                    Layout.bottomMargin: 14
                }
                Repeater {
                    id: tabs
                    property int currentIndex: 0
                    model: dlg.pages
                    delegate: AbstractButton {
                        id: nav
                        required property int index
                        required property var modelData
                        readonly property bool current: tabs.currentIndex === index
                        Layout.fillWidth: true
                        implicitHeight: 36
                        hoverEnabled: true
                        focusPolicy: Qt.StrongFocus
                        Accessible.name: modelData.title
                        Accessible.role: Accessible.PageTab
                        onClicked: tabs.currentIndex = index
                        background: Rectangle {
                            radius: 8
                            color: nav.current ? app.palette.surface2 : nav.hovered ? Qt.darker(app.palette.surface, 1.02) : "transparent"
                            border.width: nav.visualFocus ? 2 : 0
                            border.color: app.palette.accent
                        }
                        contentItem: RowLayout {
                            spacing: 10
                            Item { implicitWidth: 0 }
                            Icon {
                                Layout.alignment: Qt.AlignVCenter
                                iconName: nav.modelData.icon
                                size: 16
                                color: nav.current ? app.palette.accent : app.palette.textMuted
                            }
                            Text {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                verticalAlignment: Text.AlignVCenter
                                text: nav.modelData.title
                                color: app.palette.text
                                font.pixelSize: 13
                                font.weight: nav.current ? Font.DemiBold : Font.Normal
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
                Item { Layout.fillHeight: true }
                Text {
                    Layout.leftMargin: 10
                    text: "Sarphat " + app.appVersion
                    color: app.palette.textMuted
                    font.pixelSize: 11
                }
            }
        }

        // ---- Page ----
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 28
                Layout.rightMargin: 16
                Layout.topMargin: 16
                spacing: 12
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    spacing: 4
                    Text {
                        // fillWidth here too: on About the subtitle is hidden, and a
                        // column with no stretching child would shrink to the title
                        // and pull the close button next to it.
                        Layout.fillWidth: true
                        elide: Text.ElideRight
                        text: dlg.pages[tabs.currentIndex].title
                        color: app.palette.text
                        font.pixelSize: 20
                        font.weight: Font.DemiBold
                    }
                    Label2 {
                        Layout.fillWidth: true
                        visible: text.length > 0
                        text: dlg.pages[tabs.currentIndex].sub
                        color: app.palette.textMuted
                    }
                }
                IconButton {
                    Layout.alignment: Qt.AlignTop
                    iconName: "x"
                    label: qsTr("Close")
                    onClicked: dlg.close()
                }
            }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            Layout.preferredHeight: 0
            Layout.leftMargin: 28
            Layout.rightMargin: 28
            Layout.topMargin: 20
            Layout.bottomMargin: 24
            currentIndex: tabs.currentIndex

            // ---- General ----
            ColumnLayout {
                spacing: 20
                SettingsGroup {
                    caption: qsTr("Appearance")
                    SettingsRow {
                        divider: false
                        title: qsTr("Language")
                        hint: qsTr("Language of menus and buttons.")
                        Select {
                            model: [qsTr("Follow system"), "English", "မြန်မာ"]
                            currentIndex: ["", "en", "my"].indexOf(app.prefs.ui_language)
                            onActivated: (i) => app.setSetting("ui_language", ["", "en", "my"][i])
                            Accessible.name: qsTr("Language")
                        }
                    }
                    SettingsRow {
                        title: qsTr("Theme")
                        hint: qsTr("Colours for the library and reader.")
                        Select {
                            model: [qsTr("Follow system"), qsTr("Light"), qsTr("Paper"), qsTr("Dusk"), qsTr("Night"), qsTr("Black")]
                            currentIndex: ["auto", "light", "paper", "dusk", "night", "black"].indexOf(app.prefs.theme)
                            onActivated: (i) => app.setSetting("theme", ["auto", "light", "paper", "dusk", "night", "black"][i])
                            Accessible.name: qsTr("Theme")
                        }
                    }
                }
                SettingsGroup {
                    caption: qsTr("Playback")
                    SettingsRow {
                        divider: false
                        title: qsTr("Keep playing in the background")
                        hint: qsTr("Closing the window keeps Sarphat in the tray.")
                        Toggle { text: qsTr("Keep playing in the background"); checked: app.prefs.background_listening; onToggled: app.setSetting("background_listening", checked) }
                    }
                    SettingsRow {
                        title: qsTr("Follow along while listening")
                        hint: qsTr("Scroll the page and highlight the sentence being read.")
                        Toggle { text: qsTr("Follow along while listening"); checked: app.prefs.follow_along; onToggled: app.setSetting("follow_along", checked) }
                    }
                }
                Item { Layout.fillHeight: true }
            }

            // ---- Voices & Models ----
            ScrollView {
                id: modelsScroll
                contentWidth: availableWidth
                clip: true
                ColumnLayout {
                    width: modelsScroll.availableWidth
                    spacing: 16
                    Repeater {
                        model: app.models
                        delegate: ModelCard {
                            required property var model
                            Layout.fillWidth: true
                            row: model
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: 2
                        Label2 { text: qsTr("Disk used by models: %1").arg(app.diskUsageText); color: app.palette.textMuted; font.pixelSize: 12 }
                        Item { Layout.fillWidth: true }
                        PillButton { Layout.rightMargin: -12; small: true; flat: true; iconName: "folder-open"; text: qsTr("Open models folder"); onClicked: app.openModelsFolder() }
                    }
                }
            }

            // ---- Export ----
            ColumnLayout {
                spacing: 20
                SettingsGroup {
                    caption: qsTr("Audiobook")
                    SettingsRow {
                        divider: false
                        title: qsTr("Default quality")
                        hint: qsTr("Higher bitrates sound better and make larger files.")
                        Segmented {
                            options: ["64 kbps", "96 kbps", "128 kbps"]
                            currentIndex: [64, 96, 128].indexOf(app.prefs.bitrate)
                            onActivated: (i) => app.setSetting("bitrate", [64, 96, 128][i])
                        }
                    }
                    SettingsRow {
                        title: qsTr("While the reader is playing")
                        hint: qsTr("What exports do when you are also listening.")
                        Segmented {
                            options: [qsTr("Pause"), qsTr("Slow down")]
                            currentIndex: ["pause", "slow"].indexOf(app.prefs.export_while_playing)
                            onActivated: (i) => app.setSetting("export_while_playing", ["pause", "slow"][i])
                        }
                    }
                }
                SettingsGroup {
                    caption: qsTr("Location")
                    SettingsRow {
                        divider: false
                        title: qsTr("Export folder")
                        hint: app.prefs.export_folder || qsTr("Music folder (default)")
                        PillButton { small: true; iconName: "folder-open"; text: qsTr("Choose…"); onClicked: exportFolder.open() }
                    }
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
}
