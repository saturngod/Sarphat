import QtQuick

// Body text in the UI font. The application font carries the Myanmar
// fallback list (see app._load_fonts).
Text {
    color: app.palette.text
    font.pixelSize: 13
    wrapMode: Text.Wrap
    lineHeight: 1.15
}
