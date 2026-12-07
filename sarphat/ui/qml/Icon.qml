import QtQuick
import QtQuick.Controls.impl

// Lucide icon (https://lucide.dev, ISC), tinted to `color`.
// `iconName` is a file in ui/assets/icons without the .svg extension.
IconImage {
    property string iconName: ""
    property int size: 16
    source: iconName ? app.assetsUrl + "/icons/" + iconName + ".svg" : ""
    sourceSize.width: size
    sourceSize.height: size
    width: size
    height: size
    color: app.palette.text
    fillMode: Image.PreserveAspectFit
}
