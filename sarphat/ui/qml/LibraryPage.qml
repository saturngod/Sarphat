import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

Item {
    id: page
    property bool gridView: true
    property string filter: "all"
    property string sort: "recent"

    function refresh() { app.setLibraryView(search.text, filter, sort) }

    FileDialog {
        id: addDialog
        title: qsTr("Add books")
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("EPUB books (*.epub)")]
        onAccepted: app.importBooks(selectedFiles)
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // ---- toolbar ---------------------------------------------------------
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 60
            color: app.palette.bg
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 24
                anchors.rightMargin: 16
                spacing: 8
                Text { text: qsTr("Library"); font.pixelSize: 22; font.weight: Font.DemiBold; color: app.palette.text }
                Item { Layout.fillWidth: true }
                TextField {
                    id: search
                    placeholderText: qsTr("Search title or author")
                    Layout.preferredWidth: 240
                    onTextChanged: page.refresh()
                    Accessible.name: qsTr("Search library")
                    color: app.palette.text
                    background: Rectangle { radius: 6; color: app.palette.surface; border.color: search.activeFocus ? app.palette.accent : app.palette.border }
                }
                ComboBox {
                    id: sortBox
                    model: [qsTr("Recent"), qsTr("Title"), qsTr("Author"), qsTr("Added")]
                    Accessible.name: qsTr("Sort")
                    onActivated: (i) => { page.sort = ["recent", "title", "author", "added"][i]; page.refresh() }
                }
                IconButton { glyph: page.gridView ? "☰" : "▦"; label: page.gridView ? qsTr("List view") : qsTr("Grid view"); onClicked: page.gridView = !page.gridView }
                IconButton { glyph: "⚙"; label: qsTr("Settings"); onClicked: win.openSettings(0) }
                PillButton { text: qsTr("＋ Add books"); primary: true; onClicked: addDialog.open() }
            }
        }

        // ---- filters -----------------------------------------------------------
        RowLayout {
            Layout.leftMargin: 24
            spacing: 6
            Repeater {
                model: [["all", qsTr("All")], ["reading", qsTr("Reading")], ["finished", qsTr("Finished")], ["exported", qsTr("Exported")]]
                delegate: IconButton {
                    required property var modelData
                    label: modelData[1]
                    checkedLook: page.filter === modelData[0]
                    onClicked: { page.filter = modelData[0]; page.refresh() }
                }
            }
        }

        ScrollView {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            clip: true

            ColumnLayout {
                width: scroller.availableWidth
                spacing: 16

                // ---- Continue row ----------------------------------------------
                ColumnLayout {
                    visible: app.continueBooks.count > 0 && page.filter === "all" && search.text.length === 0
                    Layout.fillWidth: true
                    Layout.leftMargin: 24
                    Layout.rightMargin: 24
                    Layout.topMargin: 12
                    spacing: 10
                    Text { text: qsTr("Continue"); font.pixelSize: 15; font.weight: Font.DemiBold; color: app.palette.textMuted }
                    Flow {
                        Layout.fillWidth: true
                        spacing: 16
                        Repeater {
                            model: app.continueBooks
                            delegate: Card {
                                required property string id
                                required property string title
                                required property string author
                                required property real progress
                                required property string coverUrl
                                required property string chapterTitle
                                width: 360
                                height: 150
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: 12
                                    spacing: 14
                                    Cover { Layout.preferredWidth: 84; Layout.preferredHeight: 126; source: coverUrl; title: parent.parent.title }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 4
                                        Label2 { text: title; font.pixelSize: 15; font.weight: Font.DemiBold; maximumLineCount: 2; elide: Text.ElideRight; Layout.fillWidth: true }
                                        Label2 { text: chapterTitle; color: app.palette.textMuted; maximumLineCount: 1; elide: Text.ElideRight; Layout.fillWidth: true }
                                        Label2 { text: Math.round(progress * 100) + "%"; color: app.palette.textMuted }
                                        Item { Layout.fillHeight: true }
                                        RowLayout {
                                            PillButton { text: qsTr("▶ Resume listening"); primary: true; onClicked: app.resumeListening(id) }
                                            PillButton { text: qsTr("Open"); onClicked: app.openBook(id) }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // ---- Grid --------------------------------------------------------
                Flow {
                    visible: page.gridView && app.books.count > 0
                    Layout.fillWidth: true
                    Layout.leftMargin: 24
                    Layout.rightMargin: 24
                    spacing: 22
                    Repeater {
                        model: app.books
                        delegate: Item {
                            id: tile
                            required property string id
                            required property string title
                            required property string author
                            required property real progress
                            required property string coverUrl
                            required property bool exported
                            required property bool finished
                            width: 150
                            height: 262
                            Accessible.role: Accessible.Button
                            Accessible.name: title + ", " + author
                            Cover {
                                id: cover
                                width: 150; height: 210
                                source: tile.coverUrl
                                title: tile.title
                                ProgressRing { anchors.right: parent.right; anchors.bottom: parent.bottom; anchors.margins: 6; value: tile.progress; visible: tile.progress > 0 }
                                Rectangle {
                                    visible: tile.exported
                                    anchors.left: parent.left; anchors.top: parent.top; anchors.margins: 6
                                    width: 24; height: 24; radius: 12; color: app.palette.accent
                                    Text { anchors.centerIn: parent; text: "🎧"; font.pixelSize: 12 }
                                    ToolTip.visible: badgeArea.containsMouse; ToolTip.text: qsTr("Exported to MP3")
                                    MouseArea { id: badgeArea; anchors.fill: parent; hoverEnabled: true }
                                }
                            }
                            Label2 { anchors.top: cover.bottom; anchors.topMargin: 6; width: parent.width; text: tile.title; maximumLineCount: 2; elide: Text.ElideRight; font.weight: Font.DemiBold }
                            Label2 { anchors.bottom: parent.bottom; width: parent.width; text: tile.author; color: app.palette.textMuted; maximumLineCount: 1; elide: Text.ElideRight; font.pixelSize: 12 }
                            MouseArea {
                                anchors.fill: parent
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                cursorShape: Qt.PointingHandCursor
                                onClicked: (m) => { if (m.button === Qt.RightButton) bookMenu.popupFor(tile.id, tile.finished); else app.openBook(tile.id) }
                            }
                        }
                    }
                }

                // ---- List ----------------------------------------------------------
                ColumnLayout {
                    visible: !page.gridView && app.books.count > 0
                    Layout.fillWidth: true
                    Layout.leftMargin: 24
                    Layout.rightMargin: 24
                    spacing: 0
                    RowLayout {
                        Layout.fillWidth: true
                        Label2 { text: qsTr("Title"); Layout.fillWidth: true; color: app.palette.textMuted }
                        Label2 { text: qsTr("Author"); Layout.preferredWidth: 220; color: app.palette.textMuted }
                        Label2 { text: qsTr("Progress"); Layout.preferredWidth: 80; color: app.palette.textMuted }
                        Label2 { text: qsTr("Last opened"); Layout.preferredWidth: 140; color: app.palette.textMuted }
                    }
                    Repeater {
                        model: app.books
                        delegate: Rectangle {
                            required property string id
                            required property string title
                            required property string author
                            required property string progressText
                            required property real lastOpened
                            required property bool finished
                            Layout.fillWidth: true
                            implicitHeight: 40
                            color: rowArea.containsMouse ? app.palette.surface : "transparent"
                            radius: 6
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 6
                                Label2 { text: title; Layout.fillWidth: true; elide: Text.ElideRight; maximumLineCount: 1 }
                                Label2 { text: author; Layout.preferredWidth: 220; elide: Text.ElideRight; maximumLineCount: 1 }
                                Label2 { text: progressText; Layout.preferredWidth: 80 }
                                Label2 { text: lastOpened > 0 ? new Date(lastOpened * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat) : "—"; Layout.preferredWidth: 140 }
                            }
                            MouseArea {
                                id: rowArea
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                onClicked: (m) => { if (m.button === Qt.RightButton) bookMenu.popupFor(id, finished); else app.openBook(id) }
                            }
                        }
                    }
                }

                // ---- Empty state ------------------------------------------------------
                ColumnLayout {
                    visible: app.books.count === 0
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 80
                    spacing: 14
                    Text { Layout.alignment: Qt.AlignHCenter; text: "📖"; font.pixelSize: 72 }
                    Text { Layout.alignment: Qt.AlignHCenter; text: search.text || page.filter !== "all" ? qsTr("No books match") : qsTr("Drop an EPUB here"); font.pixelSize: 20; color: app.palette.text }
                    Text { Layout.alignment: Qt.AlignHCenter; text: qsTr("Books you add are copied into your library and read aloud in Burmese."); color: app.palette.textMuted }
                    PillButton { Layout.alignment: Qt.AlignHCenter; text: qsTr("＋ Add books"); primary: true; onClicked: addDialog.open() }
                }
                Item { implicitHeight: 32 }
            }
        }
    }

    Menu {
        id: bookMenu
        property string bookId: ""
        property bool finished: false
        function popupFor(id, fin) { bookId = id; finished = fin; popup() }
        MenuItem { text: qsTr("Open"); onTriggered: app.openBook(bookMenu.bookId) }
        MenuItem { text: qsTr("Export…"); onTriggered: { app.openBook(bookMenu.bookId); win.openExport() } }
        MenuItem { text: qsTr("Show MP3 folder"); onTriggered: app.showExportFolder(bookMenu.bookId) }
        MenuItem { text: bookMenu.finished ? qsTr("Mark as unread") : qsTr("Mark as finished"); onTriggered: app.markFinished(bookMenu.bookId, !bookMenu.finished) }
        MenuSeparator {}
        MenuItem { text: qsTr("Remove from library"); onTriggered: removeConfirm.openFor(bookMenu.bookId) }
    }

    Dialog {
        id: removeConfirm
        property string bookId: ""
        function openFor(id) { bookId = id; open() }
        anchors.centerIn: parent
        modal: true
        title: qsTr("Remove this book?")
        Label2 { text: qsTr("The book's copy in your library is deleted. Exported MP3 files are kept.") ; width: 360 }
        standardButtons: Dialog.Cancel | Dialog.Ok
        onAccepted: app.removeBook(bookId)
    }

    Component.onCompleted: refresh()
}
