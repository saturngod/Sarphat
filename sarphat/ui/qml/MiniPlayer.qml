import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: mini
    property bool expanded: false
    color: app.palette.surface
    implicitHeight: app.audioActive || app.playState !== "idle" ? 92 : 64
    Behavior on implicitHeight { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    Rectangle { anchors.top: parent.top; width: parent.width; height: 1; color: app.palette.border }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        spacing: 16

        // ---- left: cover + chapter + sentence preview ----
        RowLayout {
            Layout.preferredWidth: Math.max(200, mini.width * 0.27)
            Layout.maximumWidth: 380
            spacing: 10
            Cover { Layout.preferredWidth: 40; Layout.preferredHeight: 56; source: app.coverUrl; title: app.bookTitle }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Label2 { Layout.fillWidth: true; text: app.chapterTitle; font.weight: Font.DemiBold; elide: Text.ElideRight; maximumLineCount: 1 }
                Label2 {
                    Layout.fillWidth: true
                    text: app.playState === "loading" || app.playState === "buffering" || app.playState === "error" ? app.statusText
                          : app.currentSentence.length ? app.currentSentence : qsTr("Press play or click a sentence to listen")
                    color: app.playState === "error" ? app.palette.danger : app.palette.textMuted
                    elide: Text.ElideRight
                    maximumLineCount: 1
                    font.pixelSize: 12
                }
                RowLayout {
                    visible: app.playState === "error"
                    PillButton { text: qsTr("Retry"); implicitHeight: 24; onClicked: app.readFrom(Math.max(0, app.currentSegment)) }
                    PillButton { text: qsTr("Switch to Nara"); implicitHeight: 24; visible: app.modelId !== "nara-mini-v1"; onClicked: app.setModel("nara-mini-v1") }
                }
            }
        }

        // ---- centre: transport + scrubber ----
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 4
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 6
                IconButton { glyph: "⏮"; label: qsTr("Previous sentence"); onClicked: app.prevSentence() }
                IconButton { glyph: "↺"; label: qsTr("Back 15 seconds"); onClicked: app.skip(-15) }
                IconButton {
                    id: playBtn
                    accent: true
                    size: 46
                    glyphSize: 18
                    glyph: app.playState === "playing" ? "⏸" : "▶"
                    label: app.playState === "playing" ? qsTr("Pause") : qsTr("Play")
                    onClicked: app.playPause()
                    SequentialAnimation on opacity {
                        running: app.playState === "buffering" || app.playState === "loading"
                        loops: Animation.Infinite
                        NumberAnimation { to: 0.45; duration: 600; easing.type: Easing.InOutSine }
                        NumberAnimation { to: 1.0; duration: 600; easing.type: Easing.InOutSine }
                        onRunningChanged: if (!running) playBtn.opacity = 1
                    }
                    BusyIndicator { anchors.centerIn: parent; width: 54; height: 54; running: app.playState === "loading"; visible: running }
                }
                IconButton { glyph: "↻"; label: qsTr("Forward 15 seconds"); onClicked: app.skip(15) }
                IconButton { glyph: "⏭"; label: qsTr("Next sentence"); onClicked: app.nextSentence() }
            }
            RowLayout {
                Layout.fillWidth: true
                visible: app.audioActive
                spacing: 8
                Label2 { text: app.elapsedText; font.pixelSize: 11; color: app.palette.textMuted; font.features: { "tnum": 1 } }
                Item {
                    Layout.fillWidth: true
                    implicitHeight: 12
                    Accessible.role: Accessible.ProgressBar
                    Accessible.name: qsTr("Chapter position")
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width; height: 4; radius: 2; color: app.palette.surface2
                        Rectangle { width: parent.width * app.bufferedFraction; height: parent.height; radius: 2; color: app.palette.accent; opacity: 0.28 }
                        Rectangle { width: parent.width * app.playedFraction; height: parent.height; radius: 2; color: app.palette.accent }
                    }
                }
                Label2 { text: app.remainingText; font.pixelSize: 11; color: app.palette.textMuted; font.features: { "tnum": 1 } }
            }
        }

        // ---- right: speed, voice, sleep, follow ----
        RowLayout {
            spacing: 4
            IconButton {
                label: app.speed.toFixed(2).replace(/0$/, "") + "×"
                onClicked: app.cycleSpeed()
                Accessible.name: qsTr("Playback speed %1").arg(label)
                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.RightButton
                    onClicked: speedMenu.popup()
                }
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Click to change speed, right-click for more")
            }
            IconButton { label: "🗣 " + app.voiceName; onClicked: voicePop.open() }
            IconButton {
                glyph: "☾"
                label: app.sleepText.length ? qsTr("Sleep timer: %1").arg(app.sleepText) : qsTr("Sleep timer")
                checkedLook: app.sleepText.length > 0
                onClicked: sleepMenu.popup()
            }
            IconButton { glyph: "⇣"; label: app.followAlong ? qsTr("Follow along: on") : qsTr("Follow along: off"); checkedLook: app.followAlong; onClicked: app.toggleFollow() }
            IconButton { glyph: "⤢"; label: qsTr("Now playing"); onClicked: nowPlaying.open() }
        }
    }

    Menu {
        id: speedMenu
        Repeater {
            model: 51
            MenuItem {
                required property int index
                property real v: 0.5 + index * 0.05
                text: v.toFixed(2) + "×"
                checkable: true
                checked: Math.abs(app.speed - v) < 0.01
                onTriggered: app.setSpeed(v)
            }
        }
    }
    Menu {
        id: sleepMenu
        MenuItem { text: qsTr("Off"); onTriggered: app.setSleepTimer(0) }
        MenuItem { text: qsTr("15 minutes"); onTriggered: app.setSleepTimer(15) }
        MenuItem { text: qsTr("30 minutes"); onTriggered: app.setSleepTimer(30) }
        MenuItem { text: qsTr("45 minutes"); onTriggered: app.setSleepTimer(45) }
        MenuItem { text: qsTr("60 minutes"); onTriggered: app.setSleepTimer(60) }
        MenuItem { text: qsTr("End of chapter"); onTriggered: app.setSleepTimer(-1) }
    }

    // ---- Expanded "Now playing" view ----
    Popup {
        id: nowPlaying
        parent: Overlay.overlay
        width: parent ? parent.width : 800
        height: parent ? parent.height : 600
        modal: true
        background: Rectangle { color: app.palette.bg }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200 } }
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 40
            spacing: 18
            RowLayout {
                IconButton { glyph: "⌄"; label: qsTr("Close"); onClicked: nowPlaying.close() }
                Item { Layout.fillWidth: true }
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 40
                ColumnLayout {
                    Layout.preferredWidth: 320
                    spacing: 14
                    Cover { Layout.preferredWidth: 260; Layout.preferredHeight: 370; Layout.alignment: Qt.AlignHCenter; source: app.coverUrl; title: app.bookTitle }
                    Label2 { Layout.fillWidth: true; text: app.bookTitle; font.pixelSize: 18; font.weight: Font.DemiBold; horizontalAlignment: Text.AlignHCenter }
                    Label2 { Layout.fillWidth: true; text: app.bookAuthor; color: app.palette.textMuted; horizontalAlignment: Text.AlignHCenter }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Label2 { text: app.chapterTitle; color: app.palette.textMuted; font.pixelSize: 15 }
                    Label2 {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        text: app.currentSentence
                        font.pixelSize: 30
                        lineHeight: 1.7
                        verticalAlignment: Text.AlignVCenter
                    }
                    ListView {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 180
                        clip: true
                        model: app.chapters
                        delegate: ItemDelegate {
                            required property int index
                            required property string title
                            required property bool current
                            width: ListView.view.width
                            text: (index + 1) + ". " + title
                            highlighted: current
                            onClicked: app.openChapter(index)
                        }
                    }
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                IconButton { glyph: "⏮"; label: qsTr("Previous sentence"); onClicked: app.prevSentence() }
                IconButton { glyph: "↺"; label: qsTr("Back 15 seconds"); onClicked: app.skip(-15) }
                IconButton { accent: true; size: 56; glyphSize: 22; glyph: app.playState === "playing" ? "⏸" : "▶"; label: qsTr("Play / Pause"); onClicked: app.playPause() }
                IconButton { glyph: "↻"; label: qsTr("Forward 15 seconds"); onClicked: app.skip(15) }
                IconButton { glyph: "⏭"; label: qsTr("Next sentence"); onClicked: app.nextSentence() }
            }
        }
    }
}
