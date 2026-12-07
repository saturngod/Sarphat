import QtQuick
import QtQuick.Shapes

Item {
    id: ring
    property real value: 0
    property color color: app.palette.accent
    width: 26; height: 26
    Accessible.role: Accessible.ProgressBar
    Accessible.name: Math.round(value * 100) + "%"
    Rectangle { anchors.fill: parent; radius: width / 2; color: Qt.rgba(0, 0, 0, 0.45) }
    Shape {
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: "white"; strokeWidth: 3; fillColor: "transparent"; capStyle: ShapePath.RoundCap
            PathAngleArc { centerX: 13; centerY: 13; radiusX: 9; radiusY: 9; startAngle: -90; sweepAngle: 360 * Math.max(0.001, Math.min(1, ring.value)) }
        }
    }
}
