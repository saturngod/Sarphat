import QtQuick
import QtQuick.Controls

// Segmented control: a few mutually exclusive options in one pill.
Rectangle {
    id: seg
    property var options: []
    property int currentIndex: -1
    // stretch: options share the control's width evenly (use with Layout.fillWidth).
    property bool stretch: false
    signal activated(int index)
    implicitWidth: stretch ? 0 : row.implicitWidth + 6
    implicitHeight: 32
    radius: 8
    color: app.palette.surface
    border.color: app.palette.border
    Row {
        id: row
        anchors.centerIn: parent
        spacing: 2
        Repeater {
            model: seg.options
            delegate: AbstractButton {
                id: opt
                required property int index
                required property string modelData
                readonly property bool on: seg.currentIndex === index
                implicitHeight: 26
                implicitWidth: Math.max(56, label.implicitWidth + 24)
                width: seg.stretch
                       ? (seg.width - 6 - row.spacing * (seg.options.length - 1)) / seg.options.length
                       : implicitWidth
                hoverEnabled: true
                focusPolicy: Qt.StrongFocus
                Accessible.name: modelData
                Accessible.role: Accessible.RadioButton
                Accessible.checked: on
                onClicked: seg.activated(index)
                background: Rectangle {
                    radius: 6
                    color: opt.on ? app.palette.bg : opt.hovered ? app.palette.surface2 : "transparent"
                    border.width: opt.visualFocus ? 2 : (opt.on ? 1 : 0)
                    border.color: opt.visualFocus ? app.palette.accent : app.palette.border
                }
                contentItem: Text {
                    id: label
                    text: opt.modelData
                    color: opt.on ? app.palette.text : app.palette.textMuted
                    font.pixelSize: 12
                    font.weight: opt.on ? Font.DemiBold : Font.Normal
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }
        }
    }
}
