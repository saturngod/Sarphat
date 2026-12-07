import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtWebEngine
import QtWebChannel

Item {
    id: page
    property bool chromeVisible: true
    property bool popupOpen: contents.opened || appearance.opened || voicePop.opened || segMenu.visible

    function openContents(tab) { contents.tab = tab; contents.open() }
    function toggleContents() { contents.opened ? contents.close() : contents.open() }
    function closeOverlays() { contents.close(); appearance.close(); voicePop.close() }

    // Chrome fades out while reading; comes back on mouse move.
    Timer { id: hideChrome; interval: 3000; onTriggered: if (!page.popupOpen && !topHover.containsMouse && app.playState === "playing") page.chromeVisible = false }
    function poke() { chromeVisible = true; hideChrome.restart() }

    WebChannel { id: channel }

    WebEngineView {
        id: web
        anchors.top: topBar.bottom
        anchors.topMargin: page.chromeVisible ? 0 : -topBar.height
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: progressBar.top
        webChannel: channel
        Accessible.name: qsTr("Book page: %1").arg(app.chapterTitle)
        backgroundColor: app.palette.bg
        settings.javascriptCanOpenWindows: false
        settings.localContentCanAccessRemoteUrls: false
        settings.pluginsEnabled: false
        settings.focusOnNavigationEnabled: false
        onNavigationRequested: (request) => {
            if (!request.url.toString().startsWith("epub://")) request.reject()
        }
        onNewWindowRequested: (request) => {}
        onContextMenuRequested: (request) => { request.accepted = true }
        Component.onCompleted: channel.registerObject("bridge", app.pageBridge)
    }

    Connections {
        target: app
        function onLoadPage(url) { web.url = url }
        function onRunJs(code) { web.runJavaScript("if (window.sarphat) { " + code + " }") }
        function onContextMenuRequested(n, x, y, sel) { segMenu.segment = n; segMenu.selection = sel; segMenu.popup() }
        function onPlaybackChanged() { if (app.playState !== "playing") page.chromeVisible = true }
    }

    // Mouse movement anywhere brings the chrome back.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.NoButton
        propagateComposedEvents: true
        onPositionChanged: page.poke()
        z: 10
    }

    // ---- Top bar --------------------------------------------------------------
    Rectangle {
        id: topBar
        anchors.left: parent.left
        anchors.right: parent.right
        y: page.chromeVisible && !win.focusMode ? 0 : -height
        height: 62
        z: 5
        color: app.palette.bg
        Behavior on y { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: app.palette.border }
        MouseArea { id: topHover; anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.NoButton }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 4
            IconButton { glyph: "←"; label: qsTr("Library"); onClicked: app.closeBook() }
            IconButton { glyph: "☰"; label: qsTr("Contents"); onClicked: page.toggleContents() }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Label2 { Layout.fillWidth: true; text: app.bookTitle; font.weight: Font.DemiBold; elide: Text.ElideRight; maximumLineCount: 1; horizontalAlignment: Text.AlignHCenter }
                Label2 { Layout.fillWidth: true; text: app.chapterTitle; color: app.palette.textMuted; font.pixelSize: 12; elide: Text.ElideRight; maximumLineCount: 1; horizontalAlignment: Text.AlignHCenter }
            }
            ExportPill { visible: app.exportActive || app.exportText.length > 0 }
            IconButton { glyph: "⌕"; glyphSize: 18; label: qsTr("Search"); onClicked: page.openContents(2) }
            IconButton { id: aaBtn; label: qsTr("Appearance"); glyph: "Aa"; glyphSize: 14; onClicked: appearance.opened ? appearance.close() : appearance.open() }
            IconButton { id: voiceBtn; glyph: "🗣"; label: qsTr("Voice"); onClicked: voicePop.opened ? voicePop.close() : voicePop.open() }
            IconButton { glyph: "⇪"; glyphSize: 17; label: qsTr("Export"); onClicked: win.openExport() }
            IconButton { glyph: "🔖"; label: qsTr("Bookmark"); onClicked: app.addBookmark(-1, "", "") }
        }
    }

    // ---- "Back to reading position" pill --------------------------------------
    PillButton {
        id: backPill
        z: 6
        visible: app.showBackToReading
        text: qsTr("↧ Back to reading position")
        primary: true
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: mini.top
        anchors.bottomMargin: 18
        onClicked: app.backToReading()
    }

    // ---- Paginated-layout edge click zones -------------------------------------
    MouseArea {
        visible: app.prefs.layout !== "scroll"
        anchors.left: parent.left; anchors.top: web.top; anchors.bottom: web.bottom; width: 48; z: 4
        cursorShape: Qt.PointingHandCursor
        onClicked: app.turnPage(-1)
    }
    MouseArea {
        visible: app.prefs.layout !== "scroll"
        anchors.right: parent.right; anchors.top: web.top; anchors.bottom: web.bottom; width: 48; z: 4
        cursorShape: Qt.PointingHandCursor
        onClicked: app.turnPage(1)
    }

    // ---- Book progress with chapter ticks ---------------------------------------
    Item {
        id: progressBar
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: mini.top
        height: win.focusMode ? 0 : 36
        visible: !win.focusMode
        Rectangle {
            id: track
            anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top
            anchors.leftMargin: 24; anchors.rightMargin: 24; anchors.topMargin: 6
            height: 3; radius: 1.5; color: app.palette.surface2
            Rectangle { width: parent.width * app.bookFraction; height: parent.height; radius: 1.5; color: app.palette.accent }
            Repeater {
                model: app.chapterTicks
                delegate: Rectangle {
                    required property var modelData
                    x: track.width * modelData.pos - 1; y: -2; width: 2; height: 7; color: app.palette.border
                    ToolTip.visible: tickArea.containsMouse; ToolTip.text: modelData.title
                    MouseArea { id: tickArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true }
                }
            }
        }
        Label2 {
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.top: track.bottom
            anchors.topMargin: 3
            text: app.chapterProgressText
            color: app.palette.textMuted
            font.pixelSize: 11
        }
    }

    MiniPlayer {
        id: mini
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }

    ContentsDrawer { id: contents; y: topBar.height; height: page.height - topBar.height }
    AppearancePopover { id: appearance; x: aaBtn.mapToItem(page, 0, 0).x - width + aaBtn.width; y: topBar.height + 4 }
    VoicePopover { id: voicePop; x: voiceBtn.mapToItem(page, 0, 0).x - width + voiceBtn.width; y: topBar.height + 4 }

    // ---- Sentence context menu ----------------------------------------------------
    Menu {
        id: segMenu
        property int segment: -1
        property string selection: ""
        MenuItem { text: qsTr("Read from here"); onTriggered: app.readFrom(segMenu.segment) }
        MenuItem { text: qsTr("Copy"); onTriggered: app.copyText(segMenu.selection || app.segmentText(segMenu.segment)) }
        MenuItem { text: qsTr("Bookmark"); onTriggered: app.addBookmark(segMenu.segment, "", "") }
        Menu {
            title: qsTr("Highlight")
            MenuItem { text: qsTr("Yellow"); onTriggered: app.addBookmark(segMenu.segment, "yellow", "") }
            MenuItem { text: qsTr("Green"); onTriggered: app.addBookmark(segMenu.segment, "green", "") }
            MenuItem { text: qsTr("Blue"); onTriggered: app.addBookmark(segMenu.segment, "blue", "") }
            MenuItem { text: qsTr("Pink"); onTriggered: app.addBookmark(segMenu.segment, "pink", "") }
        }
        MenuItem { text: qsTr("Add note…"); onTriggered: noteDialog.openFor(segMenu.segment) }
    }

    Dialog {
        id: noteDialog
        property int segment: -1
        function openFor(n) { segment = n; noteField.text = ""; open(); noteField.forceActiveFocus() }
        anchors.centerIn: parent
        modal: true
        title: qsTr("Add note")
        standardButtons: Dialog.Cancel | Dialog.Save
        TextArea { id: noteField; implicitWidth: 380; implicitHeight: 120; wrapMode: TextArea.Wrap; placeholderText: qsTr("Your note") }
        onAccepted: app.addBookmark(segment, "yellow", noteField.text)
    }
}
