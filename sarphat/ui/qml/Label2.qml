import QtQuick

// Body text in the UI font with Myanmar fallback.
Text {
    color: app.palette.text
    font.pixelSize: 13
    font.family: Qt.application.font.family + ", Noto Sans Myanmar, Padauk"
    wrapMode: Text.Wrap
    lineHeight: 1.15
}
