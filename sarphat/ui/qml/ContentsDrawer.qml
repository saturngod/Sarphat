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

    // Row background shared by every list: rounded, hover tint, accent tint when current.
    component RowBg: Rectangle {
        property bool current: false
        property bool hovered: false
        radius: 8
        color: current ? app.palette.accent : app.palette.surface2
        opacity: current ? 0.10 : hovered ? 1 : 0
    }
    component Empty: Label2 {
        anchors.centerIn: parent
        width: parent.width - 48
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        color: app.palette.textMuted
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.topMargin: 14
        anchors.bottomMargin: 8
        spacing: 12

        // ---- Header: tabs + pin ----
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 10
            spacing: 8
            Segmented {
                Layout.fillWidth: true
                stretch: true
                options: [qsTr("Chapters"), qsTr("Bookmarks"), qsTr("Search")]
                currentIndex: drawer.tab
                onActivated: (i) => { drawer.tab = i; if (i === 2) searchField.forceActiveFocus() }
            }
            IconButton {
                iconName: drawer.pinned ? "pin-off" : "pin"
                size: 32
                checkedLook: drawer.pinned
                label: drawer.pinned ? qsTr("Unpin") : qsTr("Pin")
            onClicked: drawer.pinned = !drawer.pinned
            }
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
                spacing: 2
                leftMargin: 8
                rightMargin: 8
                boundsBehavior: Flickable.StopAtBounds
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
                    width: ListView.view.width - 16
                    implicitHeight: Math.max(40, rowContent.implicitHeight + 16)
                    topPadding: 8; bottomPadding: 8
                    leftPadding: 10; rightPadding: 12
                    hoverEnabled: true
                    Accessible.name: title + (current ? ", " + qsTr("current chapter") : "")
                    onClicked: { app.openChapter(index); if (!drawer.pinned) drawer.close() }
                    background: RowBg { current: row.current; hovered: row.hovered }
                    contentItem: RowLayout {
                        id: rowContent
                        spacing: 10
                        Label2 {
                            Layout.alignment: Qt.AlignBaseline
                            text: row.index + 1
                            Layout.preferredWidth: 24
                            horizontalAlignment: Text.AlignRight
                            font.pixelSize: 12
                            font.features: { "tnum": 1 }
                            color: row.current ? app.palette.accent : app.palette.textMuted
                        }
                        Label2 {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignBaseline
                            text: row.title
                            wrapMode: Text.WordWrap
                            maximumLineCount: 2
                            elide: Text.ElideRight
                            color: row.current ? app.palette.accent : app.palette.text
                            font.weight: row.current ? Font.DemiBold : Font.Normal
                        }
                        Label2 {
                            Layout.alignment: Qt.AlignBaseline
                            text: row.duration
                            color: app.palette.textMuted
                            font.pixelSize: 12
                            font.features: { "tnum": 1 }
                        }
                        // Export status: always reserves its slot so durations line up.
                        Item {
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 18
                            readonly property bool useIcon: row.exportState === "done" || row.exportState === "queued"
                            Icon {
                                visible: parent.useIcon
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                iconName: row.exportState === "done" ? "check" : "hourglass"
                                size: 14
                                color: row.exportState === "done" ? app.palette.success : app.palette.textMuted
                            }
                            Label2 {
                                visible: !parent.useIcon
                                anchors.fill: parent
                                horizontalAlignment: Text.AlignRight
                                verticalAlignment: Text.AlignVCenter
                                font.pixelSize: 11
                                font.features: { "tnum": 1 }
                                color: row.exportState === "failed" ? app.palette.danger : app.palette.textMuted
                                text: row.exportState === "exporting" ? Math.round(row.exportProgress * 100) + "%" : row.exportState === "failed" ? "!" : ""
                            }
                            HoverHandler { id: statusHover }
                            ToolTip.visible: statusHover.hovered && row.exportState.length > 0
                            ToolTip.text: row.exportState === "done" ? qsTr("Exported")
                                        : row.exportState === "queued" ? qsTr("Waiting to export")
                                        : row.exportState === "exporting" ? qsTr("Exporting")
                                        : row.exportState === "failed" ? qsTr("Export failed") : ""
                        }
                    }
                }
            }

            // ---- Bookmarks & highlights ----
            ListView {
                id: bookmarkList
                clip: true
                model: app.bookmarks
                spacing: 2
                leftMargin: 8
                rightMargin: 8
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar {}
                Empty { parent: bookmarkList; visible: bookmarkList.count === 0; text: qsTr("No bookmarks yet.\nRight-click a sentence to bookmark or highlight it.") }
                delegate: ItemDelegate {
                    id: bm
                    required property int index
                    required property int chapter
                    required property int segment
                    required property string excerpt
                    required property string note
                    required property string color
                    required property string chapterTitle
                    width: ListView.view.width - 16
                    topPadding: 10; bottomPadding: 10
                    leftPadding: 10; rightPadding: 4
                    hoverEnabled: true
                    onClicked: { app.jumpTo(chapter, segment); if (!drawer.pinned) drawer.close() }
                    background: RowBg { hovered: bm.hovered }
                    contentItem: RowLayout {
                        spacing: 10
                        Rectangle { Layout.preferredWidth: 3; Layout.fillHeight: true; radius: 1.5; color: bm.color === "" ? app.palette.accent : ({ yellow: "#FFD60A", green: "#34C759", blue: "#0A84FF", pink: "#FF3787" })[bm.color] }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 3
                            Label2 { Layout.fillWidth: true; text: bm.chapterTitle; color: app.palette.textMuted; font.pixelSize: 11; elide: Text.ElideRight }
                            Label2 { Layout.fillWidth: true; text: bm.excerpt; wrapMode: Text.WordWrap; maximumLineCount: 3; elide: Text.ElideRight }
                            RowLayout {
                                visible: bm.note.length > 0
                                Layout.fillWidth: true
                                spacing: 4
                                Icon { Layout.alignment: Qt.AlignTop; Layout.topMargin: 3; iconName: "pencil"; size: 12; color: app.palette.textMuted }
                                Label2 { Layout.fillWidth: true; text: bm.note; color: app.palette.textMuted; font.italic: true; wrapMode: Text.WordWrap }
                            }
                        }
                        IconButton {
                            Layout.alignment: Qt.AlignTop
                            iconName: "x"; size: 28; iconSize: 14
                            fg: app.palette.textMuted
                            opacity: bm.hovered || activeFocus ? 1 : 0
                            label: qsTr("Remove bookmark")
                            onClicked: app.removeBookmark(bm.index)
                        }
                    }
                }
            }

            // ---- Search ----
            ColumnLayout {
                spacing: 8
                TextField {
                    id: searchField
                    objectName: "drawerSearch"
                    Layout.fillWidth: true
                    Layout.leftMargin: 16
                    Layout.rightMargin: 16
                    placeholderText: qsTr("Search this book")
                    Accessible.name: qsTr("Search this book")
                    implicitHeight: 36
                    leftPadding: 34
                    rightPadding: 12
                    verticalAlignment: TextInput.AlignVCenter
                    font.pixelSize: 13
                    color: app.palette.text
                    placeholderTextColor: app.palette.textMuted
                    onAccepted: app.search(text, ignoreMarks.checked)
                    onTextChanged: searchDelay.restart()
                    Timer { id: searchDelay; interval: 350; onTriggered: app.search(searchField.text, ignoreMarks.checked) }
                    background: Rectangle {
                        radius: 8
                        color: app.palette.bg
                        border.width: searchField.activeFocus ? 2 : 1
                        border.color: searchField.activeFocus ? app.palette.accent : app.palette.border
                        Icon { x: 11; anchors.verticalCenter: parent.verticalCenter; iconName: "search"; size: 15; color: app.palette.textMuted }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Layout.leftMargin: 16
                    Layout.rightMargin: 16
                    spacing: 8
                    Label2 {
                        Layout.fillWidth: true
                        text: searchField.text.length > 0 ? qsTr("%n result(s)", "", app.searchResults.count) : ""
                        color: app.palette.textMuted
                        font.pixelSize: 12
                    }
                    Label2 { text: qsTr("Ignore diacritics"); color: app.palette.textMuted; font.pixelSize: 12 }
                    Toggle { id: ignoreMarks; text: qsTr("Ignore diacritics"); onToggled: app.search(searchField.text, checked) }
                }
                ListView {
                    id: resultList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: app.searchResults
                    spacing: 2
                    leftMargin: 8
                    rightMargin: 8
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar {}
                    Empty {
                        parent: resultList
                        visible: resultList.count === 0 && searchField.text.length > 0 && !searchDelay.running
                        text: qsTr("Nothing found. Try fewer words, or turn on Ignore diacritics.")
                    }
                    delegate: ItemDelegate {
                        id: sr
                        required property int chapter
                        required property int paragraph
                        required property string snippet
                        required property string chapterTitle
                        width: ListView.view.width - 16
                        topPadding: 10; bottomPadding: 10
                        leftPadding: 10; rightPadding: 10
                        hoverEnabled: true
                        onClicked: { app.openSearchResult(chapter, paragraph); if (!drawer.pinned) drawer.close() }
                        background: RowBg { hovered: sr.hovered }
                        contentItem: ColumnLayout {
                            spacing: 3
                            Label2 { Layout.fillWidth: true; text: sr.chapterTitle; color: app.palette.textMuted; font.pixelSize: 11; elide: Text.ElideRight }
                            Label2 { Layout.fillWidth: true; text: sr.snippet; wrapMode: Text.WordWrap; maximumLineCount: 3; elide: Text.ElideRight }
                        }
                    }
                }
            }
        }
    }
}
