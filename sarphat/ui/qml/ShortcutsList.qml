import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ScrollView {
    id: sv
    contentWidth: availableWidth
    property var items: [
        ["Space", qsTr("Play / pause")],
        ["← / →", qsTr("Previous / next sentence")],
        ["Shift + ← / →", qsTr("Previous / next paragraph")],
        [Qt.platform.os === "osx" ? "⌘ ← / →" : "Ctrl + ← / →", qsTr("Previous / next chapter")],
        ["[ / ]", qsTr("Slower / faster")],
        [Qt.platform.os === "osx" ? "⌘F" : "Ctrl+F", qsTr("Search")],
        [Qt.platform.os === "osx" ? "⌘T" : "Ctrl+T", qsTr("Contents")],
        [Qt.platform.os === "osx" ? "⌘B" : "Ctrl+B", qsTr("Bookmark")],
        [Qt.platform.os === "osx" ? "⌘E" : "Ctrl+E", qsTr("Export")],
        ["F", qsTr("Focus mode")],
        ["Esc", qsTr("Exit focus mode / close drawer")],
        ["?", qsTr("Show shortcuts")]
    ]
    GridLayout {
        width: sv.availableWidth
        columns: 2
        rowSpacing: 8
        columnSpacing: 24
        Repeater {
            model: sv.items.length * 2
            delegate: Label2 {
                required property int index
                property var it: sv.items[Math.floor(index / 2)]
                text: index % 2 === 0 ? it[0] : it[1]
                font.family: index % 2 === 0 ? (Qt.platform.os === "osx" ? "Menlo" : Qt.platform.os === "windows" ? "Consolas" : "monospace") : Qt.application.font.family
                color: index % 2 === 0 ? app.palette.accent : app.palette.text
            }
        }
    }
}
