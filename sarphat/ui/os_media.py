"""Media keys and the OS now-playing widget.

- macOS: MPNowPlayingInfoCenter + MPRemoteCommandCenter (pyobjc, optional).
- Windows: System Media Transport Controls via `winsdk` (optional).
- Linux: MPRIS over D-Bus (QtDBus).

Every backend is optional: if its dependency is missing, nothing happens and
in-app shortcuts (and Qt media keys) still work.
"""

from __future__ import annotations

import logging
import sys
from typing import Callable

log = logging.getLogger(__name__)


class MediaIntegration:
    def __init__(self, on_command: Callable[[str], None]):
        self.on_command = on_command  # "play" | "pause" | "toggle" | "next" | "previous"
        self._impl = None
        try:
            if sys.platform == "darwin":
                self._impl = _MacNowPlaying(on_command)
            elif sys.platform == "win32":
                self._impl = _WindowsSMTC(on_command)
            elif sys.platform.startswith("linux"):
                self._impl = _Mpris(on_command)
        except Exception as exc:  # optional dependency missing or bus unavailable
            log.info("OS media integration unavailable: %s", exc)
            self._impl = None

    def update(self, info: dict) -> None:
        if self._impl is not None:
            try:
                self._impl.update(info)
            except Exception:  # pragma: no cover
                log.debug("media update failed", exc_info=True)


class _MacNowPlaying:
    def __init__(self, on_command):
        import MediaPlayer  # type: ignore[import-not-found]  # pyobjc-framework-MediaPlayer

        self.mp = MediaPlayer
        center = MediaPlayer.MPRemoteCommandCenter.sharedCommandCenter()

        def handler(name):
            def h(_event):
                on_command(name)
                return 0  # MPRemoteCommandHandlerStatusSuccess
            return h

        center.togglePlayPauseCommand().addTargetWithHandler_(handler("toggle"))
        center.playCommand().addTargetWithHandler_(handler("play"))
        center.pauseCommand().addTargetWithHandler_(handler("pause"))
        center.nextTrackCommand().addTargetWithHandler_(handler("next"))
        center.previousTrackCommand().addTargetWithHandler_(handler("previous"))
        self.info = MediaPlayer.MPNowPlayingInfoCenter.defaultCenter()

    def update(self, info):
        mp = self.mp
        d = {
            mp.MPMediaItemPropertyTitle: info.get("title", ""),
            mp.MPMediaItemPropertyAlbumTitle: info.get("album", ""),
            mp.MPMediaItemPropertyArtist: info.get("artist", ""),
            mp.MPMediaItemPropertyPlaybackDuration: float(info.get("duration", 0)),
            mp.MPNowPlayingInfoPropertyElapsedPlaybackTime: float(info.get("elapsed", 0)),
            mp.MPNowPlayingInfoPropertyPlaybackRate: 1.0 if info.get("playing") else 0.0,
        }
        self.info.setNowPlayingInfo_(d)
        self.info.setPlaybackState_(1 if info.get("playing") else 2)


class _WindowsSMTC:
    def __init__(self, on_command):
        from winsdk.windows.media import MediaPlaybackType, SystemMediaTransportControlsButton  # type: ignore
        from winsdk.windows.media.playback import MediaPlayer  # type: ignore

        self.player = MediaPlayer()
        self.player.command_manager.is_enabled = False
        self.smtc = self.player.system_media_transport_controls
        self.smtc.is_play_enabled = self.smtc.is_pause_enabled = True
        self.smtc.is_next_enabled = self.smtc.is_previous_enabled = True
        self._type = MediaPlaybackType.MUSIC
        B = SystemMediaTransportControlsButton
        names = {B.PLAY: "play", B.PAUSE: "pause", B.NEXT: "next", B.PREVIOUS: "previous"}
        self.smtc.add_button_pressed(lambda _s, args: on_command(names.get(args.button, "toggle")))

    def update(self, info):
        from winsdk.windows.media import MediaPlaybackStatus  # type: ignore

        upd = self.smtc.display_updater
        upd.type = self._type
        upd.music_properties.title = info.get("title", "")
        upd.music_properties.album_title = info.get("album", "")
        upd.music_properties.artist = info.get("artist", "")
        upd.update()
        self.smtc.playback_status = MediaPlaybackStatus.PLAYING if info.get("playing") else MediaPlaybackStatus.PAUSED


class _Mpris:
    """Minimal org.mpris.MediaPlayer2 + .Player service (QtDBus)."""

    def __init__(self, on_command):
        from PySide6.QtCore import QObject, Slot
        from PySide6.QtDBus import QDBusConnection

        bus = QDBusConnection.sessionBus()
        if not bus.isConnected():
            raise RuntimeError("no session bus")

        class Player(QObject):
            @Slot()
            def PlayPause(self):  # noqa: N802
                on_command("toggle")

            @Slot()
            def Play(self):  # noqa: N802
                on_command("play")

            @Slot()
            def Pause(self):  # noqa: N802
                on_command("pause")

            @Slot()
            def Next(self):  # noqa: N802
                on_command("next")

            @Slot()
            def Previous(self):  # noqa: N802
                on_command("previous")

        self.player = Player()
        bus.registerService("org.mpris.MediaPlayer2.sarphat")
        bus.registerObject("/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", self.player,
                           QDBusConnection.RegisterOption.ExportAllSlots)

    def update(self, info):
        pass  # metadata properties need a full adaptor; commands already work
