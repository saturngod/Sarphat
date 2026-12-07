import QtQuick

// Book cover image, or a typographic placeholder when the EPUB has none.
Rectangle {
    id: root
    property string source: ""
    property string title: ""
    radius: 6
    color: app.palette.surface2
    border.color: app.palette.border
    clip: true
    Accessible.role: Accessible.Graphic
    Accessible.name: qsTr("Cover: %1").arg(root.title)
    Image {
        id: img
        anchors.fill: parent
        source: root.source
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        visible: status === Image.Ready
        sourceSize.width: 300
    }
    Text {
        visible: img.status !== Image.Ready
        anchors.fill: parent
        anchors.margins: 10
        text: root.title
        color: app.palette.textMuted
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        font.pixelSize: Math.max(10, root.width / 9)
        elide: Text.ElideRight
    }
}
