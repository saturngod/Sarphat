import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Window

ApplicationWindow {
    id: win
    width: 1180
    height: 820
    minimumWidth: 720
    minimumHeight: 520
    visible: true
    title: app.hasBook && app.page === "reader" ? app.bookTitle + " — Sarphat" : "Sarphat"
    color: app.palette.bg
    font.pixelSize: 13

    property bool focusMode: false
    visibility: focusMode ? Window.FullScreen : Window.AutomaticVisibility

    palette.window: app.palette.bg
    palette.windowText: app.palette.text
    palette.base: app.palette.surface
    palette.text: app.palette.text
    palette.button: app.palette.surface
    palette.buttonText: app.palette.text
    palette.highlight: app.palette.accent
    palette.highlightedText: app.palette.accentText
    palette.placeholderText: app.palette.textMuted
    palette.mid: app.palette.border
    palette.light: app.palette.surface2
    palette.dark: app.palette.border

    StackLayout {
        anchors.fill: parent
        currentIndex: app.page === "reader" ? 1 : 0
        LibraryPage { id: library }
        ReaderPage { id: reader }
    }

    // Drag-and-drop EPUBs anywhere on the window.
    DropArea {
        anchors.fill: parent
        keys: ["text/uri-list"]
        onEntered: (drag) => dropHint.visible = true
        onExited: dropHint.visible = false
        onDropped: (drop) => { dropHint.visible = false; app.importBooks(drop.urls) }
        Rectangle {
            id: dropHint
            visible: false
            anchors.fill: parent
            anchors.margins: 12
            radius: 16
            color: Qt.rgba(0.12, 0.43, 0.47, 0.12)
            border.color: app.palette.accent
            border.width: 2
            Text { anchors.centerIn: parent; text: qsTr("Drop EPUB files to add them"); color: app.palette.accent; font.pixelSize: 22 }
        }
    }

    SettingsDialog { id: settingsDialog }
    ExportSheet { id: exportSheet }
    ShortcutsSheet { id: shortcutsSheet }
    Onboarding { id: onboarding }

    Toast {
        id: toast
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: app.page === "reader" && !focusMode ? 150 : 32
        z: 100
    }
    Connections {
        target: app
        function onToast(msg) { toast.show(msg, false) }
        function onErrorChanged() { if (app.error.length) { toast.show(app.error, true); app.clearError() } }
    }

    function openSettings(tab) { settingsDialog.open(); settingsDialog.tab = tab || 0 }
    function openExport() { if (app.hasBook) exportSheet.open() }

    // ---- global keyboard shortcuts -------------------------------------------
    Shortcut { sequences: ["Space"]; enabled: app.page === "reader" && !anyPopupOpen(); onActivated: app.playPause() }
    Shortcut { sequences: ["Media Play", "Toggle Media Play/Pause", "Media Pause"]; onActivated: app.playPause() }
    Shortcut { sequences: ["Media Next"]; onActivated: app.nextSentence() }
    Shortcut { sequences: ["Media Previous"]; onActivated: app.prevSentence() }
    Shortcut { sequence: "Right"; enabled: app.page === "reader" && !anyPopupOpen(); onActivated: app.nextSentence() }
    Shortcut { sequence: "Left"; enabled: app.page === "reader" && !anyPopupOpen(); onActivated: app.prevSentence() }
    Shortcut { sequence: "Shift+Right"; enabled: app.page === "reader"; onActivated: app.nextParagraph(1) }
    Shortcut { sequence: "Shift+Left"; enabled: app.page === "reader"; onActivated: app.nextParagraph(-1) }
    Shortcut { sequence: "Ctrl+Right"; enabled: app.page === "reader"; onActivated: app.nextChapter(1) }
    Shortcut { sequence: "Ctrl+Left"; enabled: app.page === "reader"; onActivated: app.nextChapter(-1) }
    Shortcut { sequence: "]"; onActivated: app.nudgeSpeed(0.05) }
    Shortcut { sequence: "["; onActivated: app.nudgeSpeed(-0.05) }
    Shortcut { sequences: [StandardKey.Find]; enabled: app.page === "reader"; onActivated: reader.openContents(2) }
    Shortcut { sequence: "Ctrl+T"; enabled: app.page === "reader"; onActivated: reader.toggleContents() }
    Shortcut { sequence: "Ctrl+B"; enabled: app.page === "reader"; onActivated: app.addBookmark(-1, "", "") }
    Shortcut { sequence: "Ctrl+E"; enabled: app.page === "reader"; onActivated: win.openExport() }
    Shortcut { sequence: "Ctrl+,"; onActivated: win.openSettings(0) }
    Shortcut { sequence: "F"; enabled: app.page === "reader" && !anyPopupOpen(); onActivated: win.focusMode = !win.focusMode }
    Shortcut { sequence: "?"; onActivated: shortcutsSheet.open() }
    Shortcut { sequence: "Esc"; onActivated: { if (win.focusMode) win.focusMode = false; else reader.closeOverlays() } }
    Connections {
        target: app
        function onPageKey(key, shift, ctrl) {
            if (key === "f" && !ctrl) win.focusMode = !win.focusMode
            else if (key === "Escape") { if (win.focusMode) win.focusMode = false; else reader.closeOverlays() }
            else if (key === "?") shortcutsSheet.open()
            else if (ctrl && key === "f") reader.openContents(2)
            else if (ctrl && key === "t") reader.toggleContents()
            else if (ctrl && key === "b") app.addBookmark(-1, "", "")
            else if (ctrl && key === "e") win.openExport()
        }
    }
    function anyPopupOpen() { return settingsDialog.opened || exportSheet.opened || shortcutsSheet.opened || onboarding.opened || reader.popupOpen }

    Component.onCompleted: {
        if (!app.prefs.onboarded) onboarding.open()
    }
}
