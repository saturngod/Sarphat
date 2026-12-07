"""QApplication and main window wiring (QML shell + WebEngine book page)."""

from __future__ import annotations

import logging
import os
import sys
from pathlib import Path

UI_DIR = Path(__file__).parent / "ui"


def _set_macos_dev_app_name(name: str = "Sarphat") -> None:
    """When run from source on macOS the Dock and menu bar show the interpreter
    ("python3.12"). Rename the process bundle before Qt starts. The packaged
    Sarphat.app has its own Info.plist, so this only runs when not frozen."""
    if sys.platform != "darwin" or getattr(sys, "frozen", False):
        return
    try:
        import ctypes
        import ctypes.util

        objc = ctypes.cdll.LoadLibrary(ctypes.util.find_library("objc"))
        ctypes.cdll.LoadLibrary(ctypes.util.find_library("Foundation"))
        objc.objc_getClass.restype = ctypes.c_void_p
        objc.sel_registerName.restype = ctypes.c_void_p
        send = objc.objc_msgSend
        send.restype = ctypes.c_void_p
        send.argtypes = [ctypes.c_void_p, ctypes.c_void_p]

        def cls(n):
            return objc.objc_getClass(n.encode())

        def sel(n):
            return objc.sel_registerName(n.encode())

        bundle = send(cls("NSBundle"), sel("mainBundle"))
        info = send(bundle, sel("infoDictionary"))  # mutable at runtime in practice
        if not info:
            return
        send.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_char_p]
        ns_name = send(cls("NSString"), sel("stringWithUTF8String:"), name.encode())
        ns_key = send(cls("NSString"), sel("stringWithUTF8String:"), b"CFBundleName")
        send.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
        send(info, sel("setObject:forKey:"), ns_name, ns_key)
    except Exception:  # cosmetic only
        pass


def _load_fonts(app) -> None:
    from PySide6.QtGui import QFontDatabase

    for f in (UI_DIR / "fonts").glob("*.ttf"):
        QFontDatabase.addApplicationFont(str(f))
    # The system UI font first, then the bundled Myanmar fonts as fallbacks.
    font = app.font()
    font.setFamilies([font.family(), "Noto Sans Myanmar", "Padauk"])
    app.setFont(font)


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
    _set_macos_dev_app_name()
    app = QApplication([sys.argv[0], *argv])
    app.setApplicationName("Sarphat")
    app.setOrganizationName("Sarphat")
    app.setApplicationDisplayName("Sarphat")
    # macOS: the padded variant sits at the same size as other Dock icons.
    icon_path = UI_DIR / "assets" / ("icon-macos.png" if sys.platform == "darwin" else "icon.png")
    if icon_path.exists():
        app.setWindowIcon(QIcon(str(icon_path)))
    _load_fonts(app)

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
    # Ctrl+C in the terminal quits like the Quit menu item. Python only runs
    # signal handlers between bytecodes, so a timer wakes the interpreter.
    import signal

    from PySide6.QtCore import QTimer

    signal.signal(signal.SIGINT, lambda *_: app.quit())
    _sigint_wake = QTimer()
    _sigint_wake.timeout.connect(lambda: None)
    _sigint_wake.start(250)
    rc = app.exec()
    # Tear down QML before the controller it binds to.
    import shiboken6

    for root in engine.rootObjects():
        shiboken6.delete(root)
    shiboken6.delete(engine)
    return rc
