import QtQuick
import QtQuick.Shapes

// Circular progress. Geometry follows the item's size.
// onCover: white arc on a dark disc, for drawing over book covers.
// Otherwise: accent arc on a light track, for use inline in the UI.
Item {
    id: ring
    property real value: 0
    property bool onCover: true
    property real stroke: onCover ? 3 : 2.5
    property color color: onCover ? "white" : app.palette.accent
    property color trackColor: onCover ? Qt.rgba(1, 1, 1, 0.25) : app.palette.surface2
    implicitWidth: 26
    implicitHeight: 26
    width: implicitWidth
    height: implicitHeight
    Accessible.role: Accessible.ProgressBar
    Accessible.name: Math.round(value * 100) + "%"

    readonly property real r: (Math.min(width, height) - stroke) / 2 - (onCover ? 2 : 0)

    Rectangle { visible: ring.onCover; anchors.fill: parent; radius: width / 2; color: Qt.rgba(0, 0, 0, 0.45) }
    Shape {
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: ring.trackColor; strokeWidth: ring.stroke; fillColor: "transparent"
            PathAngleArc { centerX: ring.width / 2; centerY: ring.height / 2; radiusX: ring.r; radiusY: ring.r; startAngle: 0; sweepAngle: 360 }
        }
        ShapePath {
            strokeColor: ring.color; strokeWidth: ring.stroke; fillColor: "transparent"; capStyle: ShapePath.RoundCap
            PathAngleArc {
                centerX: ring.width / 2; centerY: ring.height / 2; radiusX: ring.r; radiusY: ring.r
                startAngle: -90; sweepAngle: 360 * Math.max(0.001, Math.min(1, ring.value))
            }
        }
    }
}
