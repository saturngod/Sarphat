import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Popup {
    id: pop
    width: 340
    padding: 16
    focus: true
    background: Card { radius: 10 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 150 } }

    ColumnLayout {
        width: parent.width
        spacing: 12

        Label2 { text: qsTr("Font"); color: app.palette.textMuted; font.pixelSize: 11 }
        ComboBox {
            id: fontBox
            Layout.fillWidth: true
            model: app.readingFonts()
            currentIndex: Math.max(0, model.indexOf(app.prefs.font))
            onActivated: (i) => app.setSetting("font", model[i])
            Accessible.name: qsTr("Reading font")
        }

        RowLayout {
            Label2 { text: qsTr("Size"); Layout.preferredWidth: 90 }
            Slider { Layout.fillWidth: true; from: 14; to: 32; stepSize: 1; value: app.prefs.font_size; onMoved: app.setSetting("font_size", value); Accessible.name: qsTr("Text size") }
            Label2 { text: app.prefs.font_size + " px"; Layout.preferredWidth: 44 }
        }
        RowLayout {
            Label2 { text: qsTr("Line height"); Layout.preferredWidth: 90 }
            Slider { Layout.fillWidth: true; from: 1.6; to: 2.4; stepSize: 0.1; value: app.prefs.line_height; onMoved: app.setSetting("line_height", value); Accessible.name: qsTr("Line height") }
            Label2 { text: app.prefs.line_height.toFixed(1); Layout.preferredWidth: 44 }
        }
        RowLayout {
            Label2 { text: qsTr("Paragraphs"); Layout.preferredWidth: 90 }
            Slider { Layout.fillWidth: true; from: 0; to: 2; stepSize: 0.1; value: app.prefs.paragraph_spacing; onMoved: app.setSetting("paragraph_spacing", value); Accessible.name: qsTr("Paragraph spacing") }
            Label2 { text: app.prefs.paragraph_spacing.toFixed(1); Layout.preferredWidth: 44 }
        }
        RowLayout {
            Label2 { text: qsTr("Margins"); Layout.preferredWidth: 90 }
            Repeater {
                model: [["narrow", qsTr("Narrow")], ["normal", qsTr("Normal")], ["wide", qsTr("Wide")]]
                IconButton { required property var modelData; label: modelData[1]; checkedLook: app.prefs.margins === modelData[0]; onClicked: app.setSetting("margins", modelData[0]) }
            }
        }
        RowLayout {
            CheckBox { text: qsTr("Justify"); checked: app.prefs.justify; onToggled: app.setSetting("justify", checked) }
            CheckBox { text: qsTr("Dim the rest"); checked: app.prefs.dim_rest; onToggled: app.setSetting("dim_rest", checked) }
        }

        Label2 { text: qsTr("Theme"); color: app.palette.textMuted; font.pixelSize: 11 }
        RowLayout {
            spacing: 8
            Repeater {
                model: [["auto", qsTr("Auto"), "#FFFFFF", "#1C1F21"], ["light", qsTr("Light"), "#FFFFFF", "#FFFFFF"], ["paper", qsTr("Paper"), "#F7F1E3", "#F7F1E3"],
                        ["dusk", qsTr("Dusk"), "#3A3D40", "#3A3D40"], ["night", qsTr("Night"), "#1C1F21", "#1C1F21"], ["black", qsTr("Black"), "#000000", "#000000"]]
                delegate: ColumnLayout {
                    required property var modelData
                    spacing: 2
                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        width: 34; height: 34; radius: 17
                        gradient: Gradient {
                            orientation: Gradient.Horizontal
                            GradientStop { position: 0.5; color: modelData[2] }
                            GradientStop { position: 0.51; color: modelData[3] }
                        }
                        border.width: app.prefs.theme === modelData[0] ? 3 : 1
                        border.color: app.prefs.theme === modelData[0] ? app.palette.accent : app.palette.border
                        Accessible.role: Accessible.RadioButton
                        Accessible.name: modelData[1]
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: app.setSetting("theme", modelData[0]) }
                    }
                    Label2 { Layout.alignment: Qt.AlignHCenter; text: modelData[1]; font.pixelSize: 10; color: app.palette.textMuted }
                }
            }
        }

        Label2 { text: qsTr("Layout"); color: app.palette.textMuted; font.pixelSize: 11 }
        RowLayout {
            Repeater {
                model: [["scroll", qsTr("Scroll")], ["one", qsTr("One page")], ["two", qsTr("Two pages")]]
                IconButton { required property var modelData; label: modelData[1]; checkedLook: app.prefs.layout === modelData[0]; onClicked: app.setSetting("layout", modelData[0]) }
            }
        }
    }
}
