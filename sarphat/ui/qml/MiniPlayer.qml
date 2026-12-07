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
        // Left and right get the same width so the transport (and the play
        // button) sits at the true centre of the bar.
        readonly property real sideWidth: Math.max(rightGroup.implicitWidth, Math.min(380, Math.max(200, mini.width * 0.27)))

        // ---- left: cover + chapter + sentence preview ----
        RowLayout {
            Layout.preferredWidth: parent.sideWidth
            Layout.maximumWidth: parent.sideWidth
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
            // Keeps this column stretchable while the scrubber is hidden: a layout
            // with no visible fillWidth child shrinks to its content, which would
            // leave the transport off-centre.
            Item { Layout.fillWidth: true; Layout.preferredHeight: 0 }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 6
                IconButton { iconName: "skip-back"; label: qsTr("Previous sentence"); onClicked: app.prevSentence() }
                IconButton { iconName: "rotate-ccw"; label: qsTr("Back 15 seconds"); onClicked: app.skip(-15) }
                IconButton {
                    id: playBtn
                    accent: true
                    size: 46
                    iconSize: 18
                    iconName: app.playState === "playing" ? "pause" : "play"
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
                IconButton { iconName: "rotate-cw"; label: qsTr("Forward 15 seconds"); onClicked: app.skip(15) }
                IconButton { iconName: "skip-forward"; label: qsTr("Next sentence"); onClicked: app.nextSentence() }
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
        Item {
            Layout.preferredWidth: parent.sideWidth
            Layout.fillHeight: true
            RowLayout {
                id: rightGroup
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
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
                IconButton { id: miniVoiceBtn; iconName: "speech"; showLabel: true; label: app.voiceName; onClicked: page.togglePopover(voicePop, miniVoiceBtn, true) }
                IconButton {
                    iconName: "moon"
                    label: app.sleepText.length ? qsTr("Sleep timer: %1").arg(app.sleepText) : qsTr("Sleep timer")
                    checkedLook: app.sleepText.length > 0
                    onClicked: sleepMenu.popup()
                }
                IconButton { iconName: "scroll-text"; label: app.followAlong ? qsTr("Follow along: on") : qsTr("Follow along: off"); checkedLook: app.followAlong; onClicked: app.toggleFollow() }
                IconButton { iconName: "maximize-2"; label: qsTr("Now playing"); onClicked: nowPlaying.open() }
            }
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
    // Every region has a fixed size, so a long or short sentence never moves the
    // cover, the chapter list or the controls.
    Popup {
        id: nowPlaying
        objectName: "nowPlaying"
        parent: Overlay.overlay
        width: parent ? parent.width : 800
        height: parent ? parent.height : 600
        modal: true
        padding: 0
        background: Rectangle { color: app.palette.bg }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200 } }
        onOpened: chapterList.positionViewAtIndex(Math.max(0, app.chapterIndex), ListView.Center)

        // ---- header ----
        Item {
            id: npHeader
            anchors { left: parent.left; right: parent.right; top: parent.top }
            height: 64
            IconButton {
                anchors { left: parent.left; leftMargin: 20; verticalCenter: parent.verticalCenter }
                iconName: "chevron-down"; label: qsTr("Close"); onClicked: nowPlaying.close()
            }
            Label2 {
                anchors.centerIn: parent
                text: qsTr("Now playing")
                font.pixelSize: 13; font.weight: Font.DemiBold
                color: app.palette.textMuted
            }
        }

        // ---- body: centred, at most 1100 wide ----
        RowLayout {
            id: npBody
            anchors { top: npHeader.bottom; bottom: npControls.top; horizontalCenter: parent.horizontalCenter; topMargin: 8; bottomMargin: 24 }
            width: Math.min(parent.width - 80, 1100)
            spacing: 48

            // left: cover and book
            ColumnLayout {
                Layout.preferredWidth: 280
                Layout.maximumWidth: 280
                Layout.alignment: Qt.AlignTop
                spacing: 12
                Cover {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: Math.min(260, npBody.height * 0.6 * 0.7)
                    Layout.preferredHeight: Layout.preferredWidth / 0.7
                    source: app.coverUrl; title: app.bookTitle
                }
                Label2 { Layout.fillWidth: true; text: app.bookTitle; font.pixelSize: 18; font.weight: Font.DemiBold; horizontalAlignment: Text.AlignHCenter; maximumLineCount: 2; elide: Text.ElideRight }
                Label2 { Layout.fillWidth: true; text: app.bookAuthor; color: app.palette.textMuted; horizontalAlignment: Text.AlignHCenter; maximumLineCount: 1; elide: Text.ElideRight }
            }

            // right: chapter, current sentence, chapter list
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 16
                Label2 { Layout.fillWidth: true; text: app.chapterTitle; color: app.palette.accent; font.pixelSize: 13; font.weight: Font.DemiBold; elide: Text.ElideRight; maximumLineCount: 1 }

                // Fixed box: its size comes from the layout, never from the text.
                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumHeight: 120
                    clip: true
                    Text {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        text: app.currentSentence.length ? app.currentSentence : qsTr("Press play to start listening.")
                        color: app.currentSentence.length ? app.palette.text : app.palette.textMuted
                        font.pixelSize: 24
                        lineHeight: 1.45
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        maximumLineCount: Math.max(1, Math.floor(parent.height / (font.pixelSize * 1.45 * 1.6)))
                    }
                }

                Label2 { text: qsTr("Chapters"); color: app.palette.textMuted; font.pixelSize: 11; font.weight: Font.DemiBold }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.min(240, npBody.height * 0.4)
                    radius: 10
                    color: app.palette.surface
                    border.color: app.palette.border
                    ListView {
                        id: chapterList
                        anchors.fill: parent
                        anchors.margins: 4
                        clip: true
                        model: app.chapters
                        ScrollBar.vertical: ScrollBar {}
                        delegate: ItemDelegate {
                            id: chRow
                            required property int index
                            required property string title
                            required property bool current
                            width: ListView.view.width
                            height: 36
                            topPadding: 0
                            bottomPadding: 0
                            onClicked: app.openChapter(index)
                            Accessible.name: title
                            contentItem: RowLayout {
                                spacing: 10
                                Label2 { text: (chRow.index + 1) + "."; color: app.palette.textMuted; font.pixelSize: 12; Layout.preferredWidth: 28; Layout.fillHeight: true; horizontalAlignment: Text.AlignRight; verticalAlignment: Text.AlignVCenter; lineHeight: 1.0; font.features: { "tnum": 1 } }
                                Label2 { Layout.fillWidth: true; Layout.fillHeight: true; text: chRow.title; elide: Text.ElideRight; maximumLineCount: 1; wrapMode: Text.NoWrap; verticalAlignment: Text.AlignVCenter; lineHeight: 1.0; color: chRow.current ? app.palette.accent : app.palette.text; font.weight: chRow.current ? Font.DemiBold : Font.Normal }
                                Icon { visible: chRow.current; iconName: "audio-lines"; size: 14; color: app.palette.accent; Layout.alignment: Qt.AlignVCenter }
                            }
                            background: Item {
                                Rectangle { anchors.fill: parent; radius: 6; color: app.palette.surface2; visible: chRow.hovered && !chRow.current }
                                Rectangle { anchors.fill: parent; radius: 6; color: app.palette.accent; opacity: 0.12; visible: chRow.current }
                            }
                        }
                    }
                }
            }
        }

        // ---- controls: progress + transport, centred in the window ----
        ColumnLayout {
            id: npControls
            anchors { bottom: parent.bottom; bottomMargin: 32; horizontalCenter: parent.horizontalCenter }
            width: Math.min(parent.width - 80, 640)
            spacing: 12
            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                opacity: app.audioActive ? 1 : 0.4
                Label2 { text: app.elapsedText || "0:00"; font.pixelSize: 11; color: app.palette.textMuted; font.features: { "tnum": 1 }; Layout.preferredWidth: 40 }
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
                Label2 { text: app.remainingText || "0:00"; font.pixelSize: 11; color: app.palette.textMuted; font.features: { "tnum": 1 }; Layout.preferredWidth: 40; horizontalAlignment: Text.AlignRight }
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 14
                IconButton { iconName: "skip-back"; label: qsTr("Previous sentence"); onClicked: app.prevSentence() }
                IconButton { iconName: "rotate-ccw"; label: qsTr("Back 15 seconds"); onClicked: app.skip(-15) }
                IconButton { accent: true; size: 60; iconSize: 22; iconName: app.playState === "playing" ? "pause" : "play"; label: app.playState === "playing" ? qsTr("Pause") : qsTr("Play"); onClicked: app.playPause() }
                IconButton { iconName: "rotate-cw"; label: qsTr("Forward 15 seconds"); onClicked: app.skip(15) }
                IconButton { iconName: "skip-forward"; label: qsTr("Next sentence"); onClicked: app.nextSentence() }
            }
        }
    }
}
