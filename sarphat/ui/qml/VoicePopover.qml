import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

Popup {
    id: pop
    width: 340
    padding: 20
    focus: true
    background: Card { radius: 12 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 150 } }

    // Same label/value columns as the Appearance popover.
    readonly property int labelWidth: 112
    readonly property int valueWidth: 44

    function modelRow(id) {
        for (var i = 0; i < app.models.count; i++) { var r = app.models.get(i); if (r.id === id) return r }
        return {}
    }

    component Caption: Label2 {
        color: app.palette.textMuted
        font.pixelSize: 11
        font.weight: Font.DemiBold
        Layout.topMargin: 6
    }
    // A voice-list-style row with a round leading badge.
    component Badge: Rectangle {
        property string letter
        property string iconName
        property bool on: false
        implicitWidth: 28; implicitHeight: 28; radius: 14
        color: on ? app.palette.accent : app.palette.surface2
        Text {
            visible: parent.iconName.length === 0
            anchors.centerIn: parent
            text: parent.letter
            color: parent.on ? app.palette.accentText : app.palette.text
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }
        Icon {
            visible: parent.iconName.length > 0
            anchors.centerIn: parent
            iconName: parent.iconName
            size: 14
            color: parent.on ? app.palette.accentText : app.palette.text
        }
    }

    ColumnLayout {
        width: parent.width
        spacing: 12

        // ---- Model ----
        Caption { text: qsTr("Model"); Layout.topMargin: 0 }
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Repeater {
                model: [["nara-mini-v1", qsTr("Nara Mini"), qsTr("fast · Burmese only")], ["howard-0.6b", qsTr("Howard"), qsTr("natural · Burmese + English")]]
                delegate: AbstractButton {
                    id: seg
                    required property var modelData
                    property var row: pop.modelRow(modelData[0])
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1  // equal halves
                    implicitHeight: 66
                    hoverEnabled: true
                    checked: app.modelId === modelData[0]
                    Accessible.name: modelData[1] + ", " + modelData[2]
                    Accessible.role: Accessible.RadioButton
                    Accessible.checked: checked
                    onClicked: row.installed ? app.setModel(modelData[0]) : app.downloadModel(modelData[0], "", [])
                    background: Rectangle {
                        radius: 10
                        color: seg.hovered && !seg.checked ? app.palette.surface2 : app.palette.bg
                        border.width: seg.checked || seg.visualFocus ? 1.5 : 1
                        border.color: seg.checked || seg.visualFocus ? app.palette.accent : app.palette.border
                        Rectangle { anchors.fill: parent; radius: parent.radius; color: app.palette.accent; opacity: seg.checked ? 0.08 : 0 }
                    }
                    contentItem: Item {
                        ColumnLayout {
                            anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top
                            anchors.leftMargin: 12; anchors.rightMargin: 10; anchors.topMargin: 10
                            spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 4
                                Label2 {
                                    Layout.fillWidth: true
                                    text: seg.modelData[1]
                                    font.weight: Font.DemiBold
                                    color: seg.checked ? app.palette.accent : app.palette.text
                                    elide: Text.ElideRight
                                }
                                Icon { visible: seg.checked; iconName: "check"; size: 14; color: app.palette.accent }
                                Icon { visible: !seg.row.installed && !seg.row.downloading; iconName: "download"; size: 14; color: app.palette.textMuted }
                            }
                            Label2 {
                                Layout.fillWidth: true
                                font.pixelSize: 11
                                color: app.palette.textMuted
                                wrapMode: Text.WordWrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                                text: seg.row.downloading ? Math.round(seg.row.progress * 100) + "%"
                                      : seg.row.installed ? seg.modelData[2] : qsTr("Download (%1)").arg(seg.row.sizeText)
                            }
                        }
                    }
                }
            }
        }
        Label2 { visible: app.modelState === "loading"; Layout.fillWidth: true; text: app.modelMessage; color: app.palette.textMuted; font.pixelSize: 12 }

        // ---- Voice ----
        Caption { text: qsTr("Voice") }
        // Rows share the popover's content edges, like every other control here.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.topMargin: -4
            spacing: 2
            ListView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(5 * 42 + 4 * spacing, contentHeight)
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: app.voices
                ScrollIndicator.vertical: ScrollIndicator {}
                delegate: ItemDelegate {
                    id: vrow
                    required property string id
                    required property string name
                    required property bool user
                    readonly property bool selected: app.voiceId === id
                    width: ListView.view.width
                    height: 42
                    // Equal visual insets: the badge edge and the play glyph sit 10 px
                    // from the row's edges (the glyph is centred in a 28 px button).
                    topPadding: 0; bottomPadding: 0
                    leftPadding: 10; rightPadding: 3
                    hoverEnabled: true
                    onClicked: app.setVoice(id)
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: name
                    Accessible.checked: selected
                    background: Rectangle {
                        radius: 8
                        color: vrow.selected ? app.palette.accent : app.palette.surface2
                        opacity: vrow.selected ? 0.10 : vrow.hovered ? 1 : 0
                    }
                    contentItem: RowLayout {
                        spacing: 10
                        Badge { on: vrow.selected; letter: vrow.name.charAt(0).toUpperCase(); iconName: vrow.user ? "mic" : "" }
                        Label2 {
                            Layout.fillWidth: true
                            text: vrow.name
                            elide: Text.ElideRight
                            color: vrow.selected ? app.palette.accent : app.palette.text
                            font.weight: vrow.selected ? Font.DemiBold : Font.Normal
                        }
                        // Fixed slots so the play buttons line up on every row.
                        Item {
                            Layout.preferredWidth: 28; Layout.preferredHeight: 28
                            IconButton {
                                anchors.fill: parent
                                visible: vrow.user
                                fg: app.palette.textMuted
                                iconName: "trash-2"; iconSize: 14; size: 28
                                label: qsTr("Remove %1").arg(vrow.name)
                                onClicked: app.removeUserVoice(vrow.id)
                            }
                        }
                        IconButton { iconName: "play"; iconSize: 14; size: 28; label: qsTr("Preview %1").arg(vrow.name); onClicked: app.previewVoice(vrow.id) }
                    }
                }
            }
            // Add a voice: same shape as a voice row.
            ItemDelegate {
                visible: app.modelId === "howard-0.6b"
                Layout.fillWidth: true
                height: 42
                implicitHeight: 42
                topPadding: 0; bottomPadding: 0
                leftPadding: 10; rightPadding: 3
                hoverEnabled: true
                onClicked: addVoice.open()
                Accessible.name: qsTr("Add my voice")
                background: Rectangle { radius: 8; color: parent.hovered ? app.palette.surface2 : "transparent" }
                contentItem: RowLayout {
                    spacing: 10
                    Rectangle {
                        implicitWidth: 28; implicitHeight: 28; radius: 14
                        color: "transparent"
                        border.color: app.palette.border
                        Icon { anchors.centerIn: parent; iconName: "plus"; size: 14; color: app.palette.accent }
                    }
                    Label2 { Layout.fillWidth: true; text: qsTr("Add my voice…"); color: app.palette.accent; font.weight: Font.DemiBold }
                }
            }
        }
        Label2 { visible: app.voices.count === 0 && app.modelState !== "loading"; Layout.fillWidth: true; text: qsTr("Download the model to choose a voice."); color: app.palette.textMuted }

        Rectangle { Layout.fillWidth: true; Layout.topMargin: 2; height: 1; color: app.palette.border }

        // ---- Playback ----
        RowLayout {
            Layout.fillWidth: true
            spacing: 12
            Label2 { text: qsTr("Speed"); Layout.preferredWidth: pop.labelWidth }
            AppSlider { Layout.fillWidth: true; from: 0.5; to: 3; stepSize: 0.05; value: app.speed; onMoved: app.setSpeed(value); Accessible.name: qsTr("Speed") }
            Label2 { text: app.speed.toFixed(2) + "×"; Layout.preferredWidth: pop.valueWidth; horizontalAlignment: Text.AlignRight; color: app.palette.textMuted; font.features: { "tnum": 1 } }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 12
            Label2 { text: qsTr("Paragraph pause"); Layout.preferredWidth: pop.labelWidth; elide: Text.ElideRight }
            Segmented {
                Layout.fillWidth: true
                stretch: true
                readonly property var keys: ["short", "normal", "long"]
                options: [qsTr("Short"), qsTr("Normal"), qsTr("Long")]
                currentIndex: keys.indexOf(app.prefs.paragraph_pause)
                onActivated: (i) => app.setSetting("paragraph_pause", keys[i])
            }
        }
        RowLayout {
            visible: app.modelId === "nara-mini-v1"
            Layout.fillWidth: true
            spacing: 12
            Label2 { text: qsTr("English words"); Layout.preferredWidth: pop.labelWidth; elide: Text.ElideRight }
            Segmented {
                Layout.fillWidth: true
                stretch: true
                readonly property var keys: ["skip", "spell"]
                options: [qsTr("Skip"), qsTr("Spell letters")]
                currentIndex: keys.indexOf(app.englishWords)
                onActivated: (i) => app.setEnglishWords(keys[i])
            }
        }

        Rectangle { Layout.fillWidth: true; Layout.topMargin: 2; height: 1; color: app.palette.border }
        PillButton {
            Layout.leftMargin: -12
            small: true; flat: true
            iconName: "settings"
            text: qsTr("Voices & Models…")
            onClicked: { pop.close(); win.openSettings(1) }
        }
    }

    Dialog {
        id: addVoice
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: qsTr("Add my voice")
        width: 420
        ColumnLayout {
            width: parent.width
            spacing: 10
            Label2 { Layout.fillWidth: true; text: qsTr("Use 5–15 seconds of clear speech. Only clone a voice with the speaker's permission."); color: app.palette.textMuted }
            TextField { id: voiceName; Layout.fillWidth: true; placeholderText: qsTr("Voice name"); text: qsTr("My voice") }
            RowLayout {
                PillButton { text: qsTr("Record…"); iconName: "mic"; onClicked: { addVoice.close(); recordDialog.open() } }
                PillButton { text: qsTr("Choose a file…"); primary: true; onClicked: clipDialog.open() }
            }
        }
        standardButtons: Dialog.Cancel
        FileDialog {
            id: clipDialog
            nameFilters: [qsTr("Audio (*.wav *.mp3 *.flac *.ogg *.m4a)")]
            onAccepted: { app.addUserVoice(selectedFile.toString(), voiceName.text); addVoice.close() }
        }
    }

    // ---- Recording: a passage to read, live level, countdown -----------------
    Dialog {
        id: recordDialog
        objectName: "recordDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        closePolicy: Popup.CloseOnEscape
        width: 480
        padding: 24
        readonly property string st: app.recordingState
        readonly property real secs: app.recordingSeconds
        readonly property bool longEnough: secs >= app.recordingMinSeconds
        onOpened: app.refreshMicrophones()
        onClosed: app.cancelRecording()
        background: Card { radius: 14 }

        function fmt(t) { const s = Math.floor(t); return "0:" + (s < 10 ? "0" : "") + s }

        ColumnLayout {
            width: parent.width
            spacing: 16

            Text {
                text: qsTr("Record your voice")
                font.pixelSize: 18
                font.weight: Font.DemiBold
                color: app.palette.text
            }
            Label2 {
                Layout.fillWidth: true
                Layout.topMargin: -6
                color: app.palette.textMuted
                text: qsTr("Read the passage below in your normal voice, in a quiet room. Record at least %1 seconds; recording stops by itself at %2.")
                      .arg(app.recordingMinSeconds).arg(app.recordingMaxSeconds)
            }

            // Passage to read
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: passage.implicitHeight + 32
                radius: 10
                color: app.palette.surface
                border.color: recordDialog.st === "recording" ? app.palette.accent : app.palette.border
                border.width: recordDialog.st === "recording" ? 2 : 1
                Text {
                    id: passage
                    anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 16 }
                    text: app.readingPassage
                    // Lines come pre-broken (one per phrase); wrapping is only a fallback.
                    wrapMode: Text.WordWrap
                    font.pixelSize: 18
                    font.family: "Noto Sans Myanmar"
                    lineHeight: 1.15
                    color: app.palette.text
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                PillButton {
                    small: true; flat: true
                    text: qsTr("Different passage")
                    enabled: recordDialog.st !== "recording"
                    onClicked: app.nextPassage()
                }
            }

            // Which microphone (several devices, or a noise-cancelling one like Krisp)
            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                Label2 { text: qsTr("Microphone"); color: app.palette.textMuted }
                Select {
                    id: micSelect
                    objectName: "micSelect"
                    Layout.fillWidth: true
                    implicitHeight: 36
                    model: app.microphones
                    currentIndex: app.microphoneIndex
                    enabled: recordDialog.st !== "recording"
                    onActivated: (i) => app.setMicrophone(i)
                    Accessible.name: qsTr("Microphone")
                }
            }

            // Level + time
            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                // Mic while idle/recording; after a take it becomes "listen back".
                Rectangle {
                    id: listenBtn
                    readonly property bool canListen: recordDialog.st === "stopped"
                    width: 36; height: 36; radius: 18
                    color: recordDialog.st === "recording" ? "#D64545" : canListen ? app.palette.accent : app.palette.surface2
                    Accessible.role: canListen ? Accessible.Button : Accessible.Graphic
                    Accessible.name: canListen ? qsTr("Listen to the recording") : ""
                    Icon {
                        anchors.centerIn: parent
                        iconName: listenBtn.canListen ? "play" : "mic"; size: 18
                        color: recordDialog.st === "recording" ? "white" : listenBtn.canListen ? app.palette.accentText : app.palette.textMuted
                    }
                    MouseArea {
                        id: listenArea
                        anchors.fill: parent
                        enabled: listenBtn.canListen
                        hoverEnabled: true
                        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                        onClicked: app.playRecording()
                    }
                    ToolTip.visible: listenArea.containsMouse && listenBtn.canListen
                    ToolTip.text: qsTr("Listen to the recording")
                    SequentialAnimation on opacity {
                        running: recordDialog.st === "recording"; loops: Animation.Infinite
                        NumberAnimation { to: 0.55; duration: 650 }
                        NumberAnimation { to: 1.0; duration: 650 }
                        onRunningChanged: if (!running) parent.opacity = 1
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    // input level
                    Rectangle {
                        Layout.fillWidth: true; height: 6; radius: 3; color: app.palette.surface2
                        Rectangle {
                            height: parent.height; radius: 3; color: app.palette.accent
                            width: parent.width * Math.min(1, Math.sqrt(app.recordingLevel) * 1.2)
                            Behavior on width { NumberAnimation { duration: 70 } }
                        }
                    }
                    // time, with the minimum marked
                    Item {
                        Layout.fillWidth: true; implicitHeight: 6
                        Rectangle { width: parent.width; height: 3; radius: 1.5; color: app.palette.surface2; anchors.verticalCenter: parent.verticalCenter }
                        Rectangle { width: parent.width * Math.min(1, recordDialog.secs / app.recordingMaxSeconds); height: 3; radius: 1.5; color: recordDialog.longEnough ? app.palette.accent : app.palette.textMuted; anchors.verticalCenter: parent.verticalCenter }
                        Rectangle { x: parent.width * app.recordingMinSeconds / app.recordingMaxSeconds; width: 1; height: 8; color: app.palette.textMuted; anchors.verticalCenter: parent.verticalCenter }
                    }
                }
                Label2 {
                    text: recordDialog.fmt(recordDialog.secs) + " / " + recordDialog.fmt(app.recordingMaxSeconds)
                    color: app.palette.textMuted
                    font.features: { "tnum": 1 }
                }
            }

            Label2 {
                Layout.fillWidth: true
                visible: app.recordingError.length > 0
                text: app.recordingError
                color: app.palette.danger
            }
            Label2 {
                Layout.fillWidth: true
                visible: recordDialog.st === "stopped" && !recordDialog.longEnough && app.recordingError.length === 0
                text: qsTr("That take is shorter than %1 seconds. Record again and read the whole passage.").arg(app.recordingMinSeconds)
                color: app.palette.textMuted
            }
            Label2 {
                Layout.fillWidth: true
                visible: recordDialog.st === "stopped" && recordDialog.longEnough && app.recordingError.length === 0
                text: qsTr("Press play to listen back, then save the voice or record again.")
                color: app.palette.textMuted
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                PillButton { text: qsTr("Cancel"); flat: true; onClicked: recordDialog.close() }
                Item { Layout.fillWidth: true }
                PillButton {
                    visible: recordDialog.st === "stopped"
                    text: qsTr("Record again")
                    onClicked: app.startRecording()
                }
                PillButton {
                    visible: recordDialog.st === "idle"
                    primary: true; iconName: "mic"
                    text: qsTr("Start recording")
                    onClicked: app.startRecording()
                }
                PillButton {
                    visible: recordDialog.st === "recording"
                    primary: true
                    enabled: recordDialog.longEnough
                    text: recordDialog.longEnough ? qsTr("Stop") : qsTr("Keep reading…")
                    onClicked: app.stopRecording()
                }
                PillButton {
                    visible: recordDialog.st === "stopped"
                    primary: true
                    enabled: recordDialog.longEnough
                    text: qsTr("Save voice")
                    onClicked: { app.saveRecording(voiceName.text); if (app.recordingError.length === 0) recordDialog.close() }
                }
            }
        }
    }
}
