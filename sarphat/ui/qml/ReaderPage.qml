import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtWebEngine
import QtWebChannel

Item {
    id: page
    objectName: "readerPage"
    property bool chromeVisible: true
    property bool popupOpen: contents.opened || appearance.opened || voicePop.opened || segMenu.visible

    function openContents(tab) { contents.tab = tab; contents.open() }
    function toggleContents() { contents.opened ? contents.close() : contents.open() }
    function closeOverlays() { contents.close(); appearance.close(); voicePop.close() }
    // Popups live on the window overlay, not inside this page, so hiding the page
    // (back to Library) leaves them on screen. Close them when the page hides; a
    // pinned contents drawer comes back when the reader is shown again.
    onVisibleChanged: {
        if (!visible) { closeOverlays(); segMenu.close(); noteDialog.close() }
        else if (contents.pinned) contents.open()
    }
    // Open a popover next to the button that opened it, kept inside the window.
    // Positions are computed at open time: a mapToItem() binding is evaluated
    // once before layout and would leave the popover off-screen.
    function openPopover(pop, btn, above) {
        const p = btn.mapToItem(page, 0, 0)
        const h = pop.implicitHeight
        pop.x = Math.max(8, Math.min(p.x + btn.width - pop.width, page.width - pop.width - 8))
        pop.y = above ? Math.max(8, p.y - h - 4) : Math.min(p.y + btn.height + 4, page.height - h - 8)
        pop.open()
    }
    function openVoice() { openPopover(voicePop, voiceBtn, false) }
    function togglePopover(pop, btn, above) { pop.opened ? pop.close() : openPopover(pop, btn, above) }

    // Chrome fades out while reading; comes back on mouse move.
    Timer { id: hideChrome; interval: 3000; onTriggered: if (!page.popupOpen && !topHover.containsMouse && app.playState === "playing") page.chromeVisible = false }
    function poke() { chromeVisible = true; hideChrome.restart() }

    WebChannel { id: channel }

    // The page never changes size when the top bar hides or shows: resizing a
    // WebEngineView flashes black while Chromium redraws. The bar lies over the
    // page instead, and the page reserves room for it with a CSS variable.
    readonly property int pageTopInset: win.focusMode ? 0 : topBar.height
    onPageTopInsetChanged: pushTopInset()
    function pushTopInset() {
        web.runJavaScript("document.documentElement.style.setProperty('--top', '" + pageTopInset + "px')")
    }

    WebEngineView {
        id: web
        anchors.top: parent.top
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
        onLoadingChanged: (request) => { if (request.status === WebEngineView.LoadSucceededStatus) page.pushTopInset() }
        onContextMenuRequested: (request) => { request.accepted = true }
        Component.onCompleted: channel.registerObject("bridge", app.pageBridge)
        onWidthChanged: page.coverForResize()
        onHeightChanged: page.coverForResize()
    }

    // While Chromium re-renders at a new size, WebEngineView shows its old
    // frame with black around it. Cover it with the page colour until the page
    // reports a frame at the new size (or a fallback timeout).
    function coverForResize() {
        if (!web.visible || web.loading || web.width <= 0 || web.height <= 0) return
        resizeCover.opacity = 1
        revealTimer.stop()
        coverFallback.restart()
    }
    Timer { id: revealTimer; interval: 60; onTriggered: { coverFallback.stop(); resizeCover.opacity = 0 } }
    Timer { id: coverFallback; interval: 2500; onTriggered: revealTimer.restart() }
    Connections {
        target: app.pageBridge
        function onPaintedSig() { if (resizeCover.opacity > 0) revealTimer.restart() }
    }
    Rectangle {
        id: resizeCover
        anchors.fill: web
        color: app.palette.bg
        opacity: 0
        visible: opacity > 0
        Behavior on opacity { enabled: resizeCover.opacity > 0; NumberAnimation { duration: 120 } }
    }

    Connections {
        target: app
        function onLoadPage(url) { web.url = url }
        function onRunJs(code) { web.runJavaScript("if (window.sarphat) { " + code + " }") }
        function onContextMenuRequested(n, x, y, sel) { segMenu.segment = n; segMenu.selection = sel; segMenu.popup() }
        function onPlaybackChanged() { if (app.playState !== "playing") page.chromeVisible = true }
    }

    // Mouse movement anywhere brings the chrome back. A HoverHandler, not a
    // MouseArea on top: a hover-enabled MouseArea swallows hover, so buttons
    // under it never become `hovered` and their tooltips never show.
    HoverHandler {
        onPointChanged: page.poke()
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
            // Both sides get the same width (the wider group's), so the title sits
            // at the true centre of the bar however many buttons each side has.
            readonly property real sideWidth: Math.max(topLeft.implicitWidth, topRight.implicitWidth)
            Item {
                Layout.preferredWidth: parent.sideWidth
                Layout.fillHeight: true
                RowLayout {
                    id: topLeft
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4
                    IconButton { iconName: "arrow-left"; label: qsTr("Library"); onClicked: app.closeBook() }
                    IconButton { iconName: "list"; label: qsTr("Contents"); onClicked: page.toggleContents() }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Label2 { Layout.fillWidth: true; text: app.bookTitle; font.weight: Font.DemiBold; elide: Text.ElideRight; maximumLineCount: 1; horizontalAlignment: Text.AlignHCenter }
                Label2 { Layout.fillWidth: true; text: app.chapterTitle; color: app.palette.textMuted; font.pixelSize: 12; elide: Text.ElideRight; maximumLineCount: 1; horizontalAlignment: Text.AlignHCenter }
            }
            Item {
                Layout.preferredWidth: parent.sideWidth
                Layout.fillHeight: true
                RowLayout {
                    id: topRight
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4
                    ExportPill { visible: app.exportActive || app.exportText.length > 0 }
                    IconButton { iconName: "search"; label: qsTr("Search"); onClicked: page.openContents(2) }
                    IconButton { id: aaBtn; label: qsTr("Appearance"); iconName: "type"; onClicked: page.togglePopover(appearance, aaBtn, false) }
                    IconButton { id: voiceBtn; iconName: "speech"; label: qsTr("Voice"); onClicked: page.togglePopover(voicePop, voiceBtn, false) }
                    IconButton { iconName: "share"; label: qsTr("Export"); onClicked: win.openExport() }
                    IconButton { iconName: "bookmark-plus"; label: qsTr("Bookmark"); onClicked: app.addBookmark(-1, "", "") }
                }
            }
        }
    }

    // ---- "Back to reading position" pill --------------------------------------
    PillButton {
        id: backPill
        z: 6
        visible: app.showBackToReading
        text: qsTr("Back to reading position")
        iconName: "arrow-down-to-line"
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
    AppearancePopover { id: appearance; objectName: "appearancePop" }
    VoicePopover { id: voicePop; objectName: "voicePop" }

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
