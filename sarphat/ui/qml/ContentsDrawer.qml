import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Drawer {
    id: drawer
    property int tab: 0
    property bool pinned: false
    edge: Qt.LeftEdge
    width: Math.min(380, parent.width * 0.85)
    modal: !pinned
    interactive: true
    background: Rectangle { color: app.palette.surface; Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: app.palette.border } }
    onOpened: if (tab === 2) searchField.forceActiveFocus()

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8
        RowLayout {
            Layout.fillWidth: true
            TabBar {
                id: tabs
                Layout.fillWidth: true
                currentIndex: drawer.tab
                onCurrentIndexChanged: drawer.tab = currentIndex
                background: Item {}
                TabButton { text: qsTr("Chapters") }
                TabButton { text: qsTr("Bookmarks") }
                TabButton { text: qsTr("Search") }
            }
            IconButton { glyph: drawer.pinned ? "📌" : "📍"; label: drawer.pinned ? qsTr("Unpin") : qsTr("Pin"); onClicked: drawer.pinned = !drawer.pinned }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: drawer.tab

            // ---- Chapters ----
            ListView {
                id: chapterList
                clip: true
                model: app.chapters
                currentIndex: app.chapterIndex
                ScrollBar.vertical: ScrollBar {}
                Component.onCompleted: positionViewAtIndex(app.chapterIndex, ListView.Center)
                delegate: ItemDelegate {
                    id: row
                    required property int index
                    required property string title
                    required property string duration
                    required property string exportState
                    required property real exportProgress
                    required property bool current
                    width: ListView.view.width
                    highlighted: current
                    Accessible.name: title
                    onClicked: { app.openChapter(index); if (!drawer.pinned) drawer.close() }
                    contentItem: RowLayout {
                        spacing: 8
                        Rectangle { visible: row.current; width: 3; Layout.fillHeight: true; color: app.palette.accent; radius: 1.5 }
                        Label2 { text: (row.index + 1) + "."; color: app.palette.textMuted; Layout.preferredWidth: 28 }
                        Label2 { Layout.fillWidth: true; text: row.title; elide: Text.ElideRight; maximumLineCount: 2; font.weight: row.current ? Font.DemiBold : Font.Normal }
                        Label2 { text: row.duration; color: app.palette.textMuted; font.pixelSize: 11 }
                        Label2 {
                            Layout.preferredWidth: 34
                            horizontalAlignment: Text.AlignRight
                            font.pixelSize: 11
                            color: row.exportState === "done" ? app.palette.success : row.exportState === "failed" ? app.palette.danger : app.palette.textMuted
                            text: row.exportState === "done" ? "✓" : row.exportState === "queued" ? "⏳" : row.exportState === "exporting" ? Math.round(row.exportProgress * 100) + "%" : row.exportState === "failed" ? "!" : ""
                            ToolTip.visible: row.hovered && text.length > 0
                            ToolTip.text: qsTr("Export: %1").arg(row.exportState)
                        }
                    }
                }
            }

            // ---- Bookmarks & highlights ----
            ListView {
                clip: true
                model: app.bookmarks
                ScrollBar.vertical: ScrollBar {}
                Label2 { anchors.centerIn: parent; visible: parent.count === 0; text: qsTr("No bookmarks yet.\nRight-click a sentence to bookmark or highlight it."); color: app.palette.textMuted; horizontalAlignment: Text.AlignHCenter }
                delegate: ItemDelegate {
                    id: bm
                    required property int index
                    required property int chapter
                    required property int segment
                    required property string excerpt
                    required property string note
                    required property string color
                    required property string chapterTitle
                    width: ListView.view.width
                    onClicked: { app.jumpTo(chapter, segment); if (!drawer.pinned) drawer.close() }
                    contentItem: RowLayout {
                        Rectangle { width: 4; Layout.fillHeight: true; radius: 2; color: bm.color === "" ? app.palette.accent : ({ yellow: "#FFD60A", green: "#34C759", blue: "#0A84FF", pink: "#FF3787" })[bm.color] }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Label2 { text: bm.chapterTitle; color: app.palette.textMuted; font.pixelSize: 11 }
                            Label2 { Layout.fillWidth: true; text: bm.excerpt; maximumLineCount: 3; elide: Text.ElideRight }
                            Label2 { visible: bm.note.length > 0; Layout.fillWidth: true; text: "✎ " + bm.note; color: app.palette.textMuted; font.italic: true }
                        }
                        IconButton { glyph: "✕"; size: 26; label: qsTr("Remove"); onClicked: app.removeBookmark(bm.index) }
                    }
                }
            }

            // ---- Search ----
            ColumnLayout {
                spacing: 6
                TextField {
                    id: searchField
                    Layout.fillWidth: true
                    placeholderText: qsTr("Search this book")
                    Accessible.name: qsTr("Search this book")
                    onAccepted: app.search(text, ignoreMarks.checked)
                    onTextChanged: searchDelay.restart()
                    Timer { id: searchDelay; interval: 350; onTriggered: app.search(searchField.text, ignoreMarks.checked) }
                }
                CheckBox { id: ignoreMarks; text: qsTr("Ignore diacritics"); onToggled: app.search(searchField.text, checked) }
                Label2 { visible: searchField.text.length > 0; text: qsTr("%n result(s)", "", app.searchResults.count); color: app.palette.textMuted; font.pixelSize: 11 }
                ListView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: app.searchResults
                    ScrollBar.vertical: ScrollBar {}
                    delegate: ItemDelegate {
                        id: sr
                        required property int chapter
                        required property int paragraph
                        required property string snippet
                        required property string chapterTitle
                        width: ListView.view.width
                        onClicked: { app.openSearchResult(chapter, paragraph); if (!drawer.pinned) drawer.close() }
                        contentItem: ColumnLayout {
                            spacing: 2
                            Label2 { text: sr.chapterTitle; color: app.palette.textMuted; font.pixelSize: 11 }
                            Label2 { Layout.fillWidth: true; text: sr.snippet; maximumLineCount: 3; elide: Text.ElideRight }
                        }
                    }
                }
            }
        }
    }
}
