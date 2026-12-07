import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Popup {
    id: pop
    width: 340
    padding: 20
    focus: true
    background: Card { radius: 12 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 150 } }

    // Shared column widths so every row lines up.
    readonly property int labelWidth: 96
    readonly property int valueWidth: 44

    component Caption: Label2 {
        color: app.palette.textMuted
        font.pixelSize: 11
        font.weight: Font.DemiBold
        Layout.topMargin: 6
    }
    component SliderRow: RowLayout {
        id: srow
        property alias title: srowLabel.text
        property alias from: srowSlider.from
        property alias to: srowSlider.to
        property alias stepSize: srowSlider.stepSize
        property real value
        property string valueText
        signal moved(real value)
        Layout.fillWidth: true
        spacing: 12
        Label2 { id: srowLabel; Layout.preferredWidth: pop.labelWidth }
        AppSlider {
            id: srowSlider
            Layout.fillWidth: true
            value: srow.value
            onMoved: srow.moved(value)
            Accessible.name: srow.title
        }
        Label2 {
            Layout.preferredWidth: pop.valueWidth
            horizontalAlignment: Text.AlignRight
            text: srow.valueText
            color: app.palette.textMuted
            font.features: { "tnum": 1 }
        }
    }
    component ToggleRow: RowLayout {
        id: trow
        property alias title: trowLabel.text
        property bool checked
        signal toggled(bool checked)
        Layout.fillWidth: true
        Label2 { id: trowLabel; Layout.fillWidth: true }
        Toggle { checked: trow.checked; text: trow.title; onToggled: trow.toggled(checked) }
    }

    ColumnLayout {
        width: parent.width
        spacing: 14

        // ---- Text ----
        Caption { text: qsTr("Text"); Layout.topMargin: 0 }
        Select {
            Layout.fillWidth: true
            implicitHeight: 36
            model: app.readingFonts()
            currentIndex: Math.max(0, model.indexOf(app.prefs.font))
            onActivated: (i) => app.setSetting("font", model[i])
            Accessible.name: qsTr("Reading font")
        }
        SliderRow {
            title: qsTr("Size"); from: 14; to: 32; stepSize: 1
            value: app.prefs.font_size; valueText: app.prefs.font_size + " px"
            onMoved: (v) => app.setSetting("font_size", v)
        }
        SliderRow {
            title: qsTr("Line height"); from: 1.6; to: 2.4; stepSize: 0.1
            value: app.prefs.line_height; valueText: app.prefs.line_height.toFixed(1)
            onMoved: (v) => app.setSetting("line_height", v)
        }
        SliderRow {
            title: qsTr("Paragraphs"); from: 0; to: 2; stepSize: 0.1
            value: app.prefs.paragraph_spacing; valueText: app.prefs.paragraph_spacing.toFixed(1)
            onMoved: (v) => app.setSetting("paragraph_spacing", v)
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 12
            Label2 { text: qsTr("Margins"); Layout.preferredWidth: pop.labelWidth }
            Segmented {
                Layout.fillWidth: true
                stretch: true
                readonly property var keys: ["narrow", "normal", "wide"]
                options: [qsTr("Narrow"), qsTr("Normal"), qsTr("Wide")]
                currentIndex: keys.indexOf(app.prefs.margins)
                onActivated: (i) => app.setSetting("margins", keys[i])
            }
        }
        ToggleRow { title: qsTr("Justify text"); checked: app.prefs.justify; onToggled: (c) => app.setSetting("justify", c) }
        ToggleRow { title: qsTr("Dim the rest while reading"); checked: app.prefs.dim_rest; onToggled: (c) => app.setSetting("dim_rest", c) }

        Rectangle { Layout.fillWidth: true; Layout.topMargin: 2; height: 1; color: app.palette.border }

        // ---- Theme ----
        Caption { text: qsTr("Theme") }
        RowLayout {
            Layout.fillWidth: true
            spacing: 0
            Repeater {
                model: [["auto", qsTr("Auto"), "#FFFFFF", "#1C1F21"], ["light", qsTr("Light"), "#FFFFFF", "#FFFFFF"], ["paper", qsTr("Paper"), "#F7F1E3", "#F7F1E3"],
                        ["dusk", qsTr("Dusk"), "#3A3D40", "#3A3D40"], ["night", qsTr("Night"), "#1C1F21", "#1C1F21"], ["black", qsTr("Black"), "#000000", "#000000"]]
                delegate: AbstractButton {
                    id: sw
                    required property var modelData
                    readonly property bool on: app.prefs.theme === modelData[0]
                    Layout.fillWidth: true
                    implicitHeight: 58
                    hoverEnabled: true
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: modelData[1]
                    Accessible.checked: on
                    onClicked: app.setSetting("theme", modelData[0])
                    contentItem: Column {
                        spacing: 4
                        Rectangle {
                            anchors.horizontalCenter: parent.horizontalCenter
                            width: 32; height: 32; radius: 16
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0.5; color: sw.modelData[2] }
                                GradientStop { position: 0.51; color: sw.modelData[3] }
                            }
                            border.width: 1
                            border.color: app.palette.border
                            // Selection ring drawn outside the swatch so its size never changes.
                            Rectangle {
                                anchors.centerIn: parent
                                width: parent.width + 8; height: width; radius: width / 2
                                color: "transparent"
                                border.width: 2
                                border.color: sw.on ? app.palette.accent : sw.hovered ? app.palette.border : "transparent"
                            }
                        }
                        Label2 {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: sw.modelData[1]
                            font.pixelSize: 11
                            color: sw.on ? app.palette.text : app.palette.textMuted
                            font.weight: sw.on ? Font.DemiBold : Font.Normal
                        }
                    }
                    background: Item {}
                }
            }
        }

        // ---- Layout ----
        Caption { text: qsTr("Layout") }
        Segmented {
            Layout.fillWidth: true
            stretch: true
            readonly property var keys: ["scroll", "one", "two"]
            options: [qsTr("Scroll"), qsTr("One page"), qsTr("Two pages")]
            currentIndex: keys.indexOf(app.prefs.layout)
            onActivated: (i) => app.setSetting("layout", keys[i])
        }
    }
}
