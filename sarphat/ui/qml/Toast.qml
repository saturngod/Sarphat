import QtQuick

Rectangle {
    id: toast
    property alias text: label.text
    property bool isError: false
    signal dismissed()
    radius: 10
    color: isError ? app.palette.danger : app.palette.text
    implicitWidth: label.width + 40
    implicitHeight: label.implicitHeight + 20
    opacity: 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    Accessible.role: Accessible.AlertMessage
    Accessible.name: label.text
    Text {
        id: label
        anchors.centerIn: parent
        width: Math.min(520, Math.ceil(metrics.advanceWidth) + 4)
        color: app.palette.bg
        wrapMode: Text.Wrap
        font.pixelSize: 13
    }
    // Measure the unwrapped width; a wrapped Text's implicitWidth shrinks with it.
    TextMetrics { id: metrics; font: label.font; text: label.text }
    Timer { id: hide; interval: toast.isError ? 7000 : 3000; onTriggered: { toast.opacity = 0; toast.dismissed() } }
    MouseArea { anchors.fill: parent; onClicked: { toast.opacity = 0; toast.dismissed() } }
    function show(msg, err) { label.text = msg; isError = !!err; opacity = 1; hide.restart() }
}
