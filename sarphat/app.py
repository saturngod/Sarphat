"""QApplication and main window wiring (QML shell + WebEngine book page)."""

from __future__ import annotations

import logging
import os
import sys
from pathlib import Path

UI_DIR = Path(__file__).parent / "ui"


def _load_fonts() -> None:
    from PySide6.QtGui import QFontDatabase

    for f in (UI_DIR / "fonts").glob("*.ttf"):
        QFontDatabase.addApplicationFont(str(f))


def _translator(app, language: str):
    from PySide6.QtCore import QLocale, QTranslator

    lang = language or ("my" if QLocale.system().language() == QLocale.Language.Burmese else "en")
    if lang == "en":
        return None
    tr = QTranslator(app)
    qm = UI_DIR.parent / "i18n" / f"sarphat_{lang}.qm"
    if qm.exists() and tr.load(str(qm)):
        app.installTranslator(tr)
        return tr
    return None


def run(argv: list[str]) -> int:
    logging.basicConfig(level=os.environ.get("SARPHAT_LOG", "WARNING"))
    os.environ.setdefault("QT_QUICK_CONTROLS_STYLE", "Basic")
    # WebEngine: no remote content, quiet logs.
    os.environ.setdefault("QTWEBENGINE_CHROMIUM_FLAGS", "--disable-features=DnsOverHttps --log-level=3")

    from PySide6.QtCore import QCoreApplication, Qt, QUrl
    from PySide6.QtGui import QIcon
    from PySide6.QtQml import QQmlApplicationEngine
    from PySide6.QtWebEngineQuick import QtWebEngineQuick
    from PySide6.QtWidgets import QApplication, QMenu, QSystemTrayIcon

    from .ui.epub_scheme import register_scheme

    register_scheme()
    QCoreApplication.setAttribute(Qt.ApplicationAttribute.AA_ShareOpenGLContexts)
    QtWebEngineQuick.initialize()
    app = QApplication([sys.argv[0], *argv])
    app.setApplicationName("Sarphat")
    app.setOrganizationName("Sarphat")
    app.setApplicationDisplayName("Sarphat")
    icon_path = UI_DIR / "assets" / "icon.png"
    if icon_path.exists():
        app.setWindowIcon(QIcon(str(icon_path)))
    _load_fonts()

    from PySide6.QtWebEngineCore import QWebEngineProfile, QWebEngineSettings

    from .ui.controllers import AppController
    from .ui.epub_scheme import EpubSchemeHandler
    from .ui.os_media import MediaIntegration

    handler = EpubSchemeHandler(app)
    profile = QWebEngineProfile.defaultProfile()
    profile.installUrlSchemeHandler(b"epub", handler)
    s = profile.settings()
    s.setAttribute(QWebEngineSettings.WebAttribute.LocalContentCanAccessRemoteUrls, False)
    s.setAttribute(QWebEngineSettings.WebAttribute.PluginsEnabled, False)
    s.setAttribute(QWebEngineSettings.WebAttribute.AutoLoadImages, True)
    s.setAttribute(QWebEngineSettings.WebAttribute.JavascriptCanOpenWindows, False)

    controller = AppController(handler)
    translator = _translator(app, controller.settings.ui_language)

    engine = QQmlApplicationEngine()
    engine.rootContext().setContextProperty("app", controller)

    def set_language(lang: str) -> None:
        nonlocal translator
        if translator is not None:
            app.removeTranslator(translator)
        translator = _translator(app, lang)
        engine.retranslate()

    controller.languageRequested.connect(set_language)

    # Tray: background listening + export notifications.
    tray = None
    if QSystemTrayIcon.isSystemTrayAvailable():
        tray = QSystemTrayIcon(app.windowIcon(), app)
        menu = QMenu()
        menu.addAction(QCoreApplication.translate("tray", "Play / Pause"), controller.playPause)
        menu.addAction(QCoreApplication.translate("tray", "Next sentence"), controller.nextSentence)
        menu.addSeparator()
        menu.addAction(QCoreApplication.translate("tray", "Quit Sarphat"), app.quit)
        tray.setContextMenu(menu)
        tray.setToolTip("Sarphat")
        tray.show()
        controller.exportFinished.connect(lambda msg: tray.showMessage("Sarphat", msg))

    media = MediaIntegration(lambda cmd: {
        "toggle": controller.playPause, "play": controller.playPause, "pause": controller.playPause,
        "next": controller.nextSentence, "previous": controller.prevSentence,
    }[cmd]())
    controller.media_info_changed.connect(lambda: media.update(controller.media_info()))
    controller.playbackChanged.connect(lambda: media.update(controller.media_info()))

    engine.load(QUrl.fromLocalFile(str(UI_DIR / "qml" / "Main.qml")))
    if not engine.rootObjects():
        return 1
    app.aboutToQuit.connect(controller.shutdown)
    # Files passed on the command line (or opened from the OS) are imported.
    files = [a for a in argv if a.lower().endswith(".epub") and Path(a).exists()]
    if files:
        controller.importBooks([QUrl.fromLocalFile(str(Path(f).resolve())).toString() for f in files])
    app.setQuitOnLastWindowClosed(not controller.settings.background_listening)
    rc = app.exec()
    # Tear down QML before the controller it binds to.
    import shiboken6

    for root in engine.rootObjects():
        shiboken6.delete(root)
    shiboken6.delete(engine)
    return rc
