import json
import os
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from app.errors import (
    PlaybackResolutionError,
    ProviderUnavailableError,
    UnsupportedProviderError,
)
from app.generated.resolver_v1 import SourceIdentity
from app.youtube import playback as playback_module
from app.youtube.playback import YouTubeMusicPlayback, YtDlpAudioPayload


class YouTubeMusicPlaybackTest(unittest.TestCase):
    def setUp(self) -> None:
        playback_module._BOTGATE_UNTIL = 0.0
        playback_module._COOKIE_FALLBACK_UNTIL = 0.0

    def tearDown(self) -> None:
        playback_module._BOTGATE_UNTIL = 0.0
        playback_module._COOKIE_FALLBACK_UNTIL = 0.0
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_rejects_a_different_provider(self, run) -> None:
        with self.assertRaises(UnsupportedProviderError):
            YouTubeMusicPlayback().resolve(
                SourceIdentity(
                    provider_id="other_provider",
                    external_id="abc123",
                )
            )

        run.assert_not_called()

    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_translates_a_yt_dlp_failure(self, run) -> None:
        run.side_effect = subprocess.CalledProcessError(
            returncode=1,
            cmd=["yt-dlp"],
            stderr="provider details must not reach the API",
        )

        with self.assertRaises(PlaybackResolutionError):
            YouTubeMusicPlayback().resolve(
                SourceIdentity(
                    provider_id="youtube_music",
                    external_id="abc123",
                )
            )

        self.assertEqual(run.call_count, 1)

    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_translates_unavailable_yt_dlp(self, run) -> None:
        for failure in [
            subprocess.TimeoutExpired(cmd=["yt-dlp"], timeout=30),
            FileNotFoundError("yt-dlp"),
        ]:
            with self.subTest(failure=type(failure).__name__):
                run.side_effect = failure

                with self.assertRaises(ProviderUnavailableError):
                    YouTubeMusicPlayback().resolve(
                        SourceIdentity(
                            provider_id="youtube_music",
                            external_id="abc123",
                        )
                    )

    @patch("app.youtube.playback.requests.get")
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_calls_yt_dlp_and_maps_the_contract(self, run, get) -> None:
        def resolve_format(*args, **kwargs):
            return subprocess.CompletedProcess(
                args=["yt-dlp"],
                returncode=0,
                stdout=json.dumps(
                    {
                        "url": "https://media.example.test/audio",
                        "http_headers": {"User-Agent": "test"},
                        "acodec": "opus",
                        "abr": 128.5,
                        "duration": 337.25,
                    }
                ),
                stderr="",
            )

        run.side_effect = resolve_format
        get.return_value.__enter__.return_value.status_code = 206

        resolved = YouTubeMusicPlayback().resolve(
            SourceIdentity(
                provider_id="youtube_music",
                external_id="abc123",
            )
        )

        self.assertEqual(run.call_count, 1)
        self.assertEqual(run.call_args.args[0][4], "bestaudio[ext=m4a]/bestaudio")
        self.assertGreaterEqual(get.call_count, 1)
        for call in get.call_args_list:
            self.assertEqual(call.args[0], "https://media.example.test/audio")
            self.assertEqual(
                call.kwargs,
                {
                    "headers": {"User-Agent": "test", "Range": "bytes=0-"},
                    "stream": True,
                    "allow_redirects": True,
                    "timeout": (5, 10),
                },
            )
        self.assertEqual(
            resolved.model_dump(mode="json"),
            {
                "url": "https://media.example.test/audio",
                "headers": {"User-Agent": "test"},
                "expires_at": None,
                "media": {
                    "content_type": None,
                    "content_length_bytes": None,
                    "codec": "opus",
                    "bitrate_kbps": 128.5,
                    "duration_ms": 337250,
                },
            },
        )

    @patch("app.youtube.playback._AUDIO_FORMATS", ("slow", "fast"))
    @patch("app.youtube.playback._resolve_candidate")
    def test_resolve_returns_when_the_first_candidate_succeeds(
        self,
        resolve_candidate,
    ) -> None:
        slow_started = threading.Event()
        release_slow = threading.Event()
        slow_finished = threading.Event()
        resolution_finished = threading.Event()
        result = []
        failures = []

        payload = YtDlpAudioPayload(
            url="https://media.example.test/audio",
            acodec="opus",
        )

        def resolve_format(video_id, audio_format, use_cookies=False):
            if audio_format == "slow":
                slow_started.set()
                release_slow.wait(timeout=1)
                slow_finished.set()
            return payload, 206

        def resolve() -> None:
            try:
                result.append(
                    YouTubeMusicPlayback().resolve(
                        SourceIdentity(
                            provider_id="youtube_music",
                            external_id="abc123",
                        )
                    )
                )
            except BaseException as error:
                failures.append(error)
            finally:
                resolution_finished.set()

        resolve_candidate.side_effect = resolve_format
        resolver_thread = threading.Thread(target=resolve)
        resolver_thread.start()

        try:
            self.assertTrue(slow_started.wait(timeout=1))
            self.assertTrue(resolution_finished.wait(timeout=1))
            self.assertEqual(len(failures), 0)
            self.assertEqual(str(result[0].url), "https://media.example.test/audio")
        finally:
            release_slow.set()
            self.assertTrue(slow_finished.wait(timeout=1))
            resolver_thread.join(timeout=1)
            self.assertFalse(resolver_thread.is_alive())

    @patch("app.youtube.playback._AUDIO_FORMATS", ("opus", "aac"))
    @patch("app.youtube.playback.requests.get")
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_falls_back_when_the_first_url_is_rejected(
        self,
        run,
        get,
    ) -> None:
        def resolve_format(command, **kwargs):
            is_opus = command[4] == "opus"
            return subprocess.CompletedProcess(
                args=["yt-dlp"],
                returncode=0,
                stdout=json.dumps(
                    {
                        "url": (
                            "https://media.example.test/opus"
                            if is_opus
                            else "https://media.example.test/aac"
                        ),
                        "acodec": "opus" if is_opus else "mp4a.40.2",
                    }
                ),
                stderr="",
            )

        def validate_format(url, **kwargs):
            response = unittest.mock.MagicMock()
            response.__enter__.return_value.status_code = (
                403 if url.endswith("/opus") else 206
            )
            return response

        run.side_effect = resolve_format
        get.side_effect = validate_format

        resolved = YouTubeMusicPlayback().resolve(
            SourceIdentity(
                provider_id="youtube_music",
                external_id="abc123",
            )
        )

        self.assertEqual(str(resolved.url), "https://media.example.test/aac")
        self.assertEqual(resolved.media.codec, "mp4a.40.2")
        self.assertEqual(run.call_count, 2)

    @patch("app.youtube.playback._AUDIO_FORMATS", ("bestaudio",))
    @patch("app.youtube.playback.time.sleep")
    @patch("app.youtube.playback.requests.get")
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_retries_with_fresh_urls_after_a_rejected_pass(
        self,
        run,
        get,
        sleep,
    ) -> None:
        run.return_value = subprocess.CompletedProcess(
            args=["yt-dlp"],
            returncode=0,
            stdout=json.dumps(
                {
                    "url": "https://media.example.test/audio",
                    "acodec": "opus",
                }
            ),
            stderr="",
        )

        rejected = unittest.mock.MagicMock()
        rejected.__enter__.return_value.status_code = 403
        accepted = unittest.mock.MagicMock()
        accepted.__enter__.return_value.status_code = 206
        get.side_effect = [rejected, accepted]

        resolved = YouTubeMusicPlayback().resolve(
            SourceIdentity(
                provider_id="youtube_music",
                external_id="abc123",
            )
        )

        self.assertEqual(str(resolved.url), "https://media.example.test/audio")
        self.assertEqual(run.call_count, 2)
        sleep.assert_called_once_with(0.2)

    @patch("app.youtube.playback.requests.get")
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_attaches_and_detaches_cookies_around_botgate(
        self,
        run,
        get,
    ) -> None:
        observed_cookie_paths: list[Path | None] = []
        observed_cookie_contents: list[str] = []
        botgate_active = True

        def fake_run(command, **kwargs):
            if "--cookies" in command:
                idx = command.index("--cookies")
                cookie_path = Path(command[idx + 1])
                observed_cookie_paths.append(cookie_path)
                observed_cookie_contents.append(cookie_path.read_text(encoding="utf-8"))
            else:
                observed_cookie_paths.append(None)
                if botgate_active:
                    raise subprocess.CalledProcessError(
                        returncode=1,
                        cmd=["yt-dlp"],
                        stderr="ERROR: [youtube] abc123: Sign in to confirm you're not a bot.\n",
                    )
            return subprocess.CompletedProcess(
                args=["yt-dlp"],
                returncode=0,
                stdout=json.dumps(
                    {
                        "url": "https://media.example.test/audio",
                        "acodec": "mp4a.40.2",
                    }
                ),
                stderr="",
            )

        run.side_effect = fake_run
        get.return_value.__enter__.return_value.status_code = 206

        with tempfile.TemporaryDirectory() as tmpdir:
            src_cookies = Path(tmpdir) / "cookies.txt"
            src_cookies.write_text("# Netscape HTTP Cookie File\n", encoding="utf-8")

            with patch.dict(
                os.environ,
                {
                    "WHIO_YTM_COOKIES_FILE": str(src_cookies),
                    "WHIO_YTM_COOKIE_FALLBACK_SECONDS": "60",
                },
            ):
                # 1. Starts cookie-less, hits botgate, immediately retries with cookies.
                YouTubeMusicPlayback().resolve(
                    SourceIdentity(provider_id="youtube_music", external_id="abc123")
                )
                self.assertEqual(len(observed_cookie_paths), 2)
                self.assertIsNone(observed_cookie_paths[0])
                self.assertIsNotNone(observed_cookie_paths[1])
                self.assertNotEqual(observed_cookie_paths[1], src_cookies)
                self.assertFalse(observed_cookie_paths[1].exists())
                self.assertEqual(
                    observed_cookie_contents, ["# Netscape HTTP Cookie File\n"]
                )

                # 2. Next track during sticky window uses cookies directly (1 call).
                YouTubeMusicPlayback().resolve(
                    SourceIdentity(provider_id="youtube_music", external_id="def456")
                )
                self.assertEqual(len(observed_cookie_paths), 3)
                self.assertIsNotNone(observed_cookie_paths[2])
                self.assertFalse(observed_cookie_paths[2].exists())

                # 3. Once the sticky window expires and IP is clear, detaches cookies.
                playback_module._COOKIE_FALLBACK_UNTIL = 0.0
                botgate_active = False
                YouTubeMusicPlayback().resolve(
                    SourceIdentity(provider_id="youtube_music", external_id="ghi789")
                )
                self.assertEqual(len(observed_cookie_paths), 4)
                self.assertIsNone(observed_cookie_paths[3])

    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_ignores_missing_cookies_file_with_warning(
        self,
        run,
    ) -> None:
        run.side_effect = subprocess.CalledProcessError(
            returncode=1,
            cmd=["yt-dlp"],
            stderr="ERROR: [youtube] abc123: Sign in to confirm you're not a bot.\n",
        )

        with (
            patch.dict(
                os.environ, {"WHIO_YTM_COOKIES_FILE": "/nonexistent/cookies.txt"}
            ),
            self.assertLogs("uvicorn.error.app.youtube.playback", level="WARNING") as logs,
            self.assertRaises(PlaybackResolutionError),
        ):
            YouTubeMusicPlayback().resolve(
                SourceIdentity(
                    provider_id="youtube_music",
                    external_id="abc123",
                )
            )

        self.assertNotIn("--cookies", run.call_args.args[0])
        self.assertTrue(
            any("configured cookies file does not exist" in entry for entry in logs.output)
        )

    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_logs_sanitized_yt_dlp_error_without_leaking_to_api(
        self,
        run,
    ) -> None:
        run.side_effect = subprocess.CalledProcessError(
            returncode=1,
            cmd=["yt-dlp"],
            stderr=(
                "WARNING: old version\n"
                "ERROR: [youtube] abc123: Sign in to confirm you're not a bot.\n"
            ),
        )

        with (
            self.assertLogs("uvicorn.error.app.youtube.playback", level="WARNING") as logs,
            self.assertRaises(PlaybackResolutionError) as ctx,
        ):
            YouTubeMusicPlayback().resolve(
                SourceIdentity(
                    provider_id="youtube_music",
                    external_id="abc123",
                )
            )

        self.assertNotIn("Sign in to confirm", str(ctx.exception))
        self.assertTrue(
            any(
                "detail=ERROR: [youtube] abc123: Sign in to confirm you're not a bot."
                in entry
                for entry in logs.output
            )
        )

    @patch("app.youtube.playback._PLAYBACK_SEMAPHORE", threading.BoundedSemaphore(1))
    @patch("app.youtube.playback.requests.get")
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_respects_playback_concurrency_semaphore(
        self,
        run,
        get,
    ) -> None:
        active = 0
        peak = 0
        lock = threading.Lock()
        first_entered = threading.Event()
        release_first = threading.Event()

        def fake_run(command, **kwargs):
            nonlocal active, peak
            with lock:
                active += 1
                peak = max(peak, active)
            if not first_entered.is_set():
                first_entered.set()
                release_first.wait(timeout=1)
            with lock:
                active -= 1
            return subprocess.CompletedProcess(
                args=["yt-dlp"],
                returncode=0,
                stdout=json.dumps(
                    {
                        "url": "https://media.example.test/audio",
                        "acodec": "mp4a.40.2",
                    }
                ),
                stderr="",
            )

        run.side_effect = fake_run
        get.return_value.__enter__.return_value.status_code = 206

        errors: list[BaseException] = []

        def worker(vid: str) -> None:
            try:
                YouTubeMusicPlayback().resolve(
                    SourceIdentity(provider_id="youtube_music", external_id=vid)
                )
            except BaseException as exc:
                errors.append(exc)

        t1 = threading.Thread(target=worker, args=("vid1",))
        t2 = threading.Thread(target=worker, args=("vid2",))
        t1.start()
        self.assertTrue(first_entered.wait(timeout=1))
        t2.start()
        time.sleep(0.05)
        release_first.set()
        t1.join(timeout=2)
        t2.join(timeout=2)

        self.assertEqual(errors, [])
        self.assertEqual(peak, 1)

    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_opens_botgate_cooldown_and_skips_retry_storm(self, run) -> None:
        run.side_effect = subprocess.CalledProcessError(
            returncode=1,
            cmd=["yt-dlp"],
            stderr="ERROR: [youtube] abc123: Sign in to confirm you're not a bot.\n",
        )

        with patch.dict(os.environ, {"WHIO_YTM_BOTGATE_COOLDOWN_SECONDS": "30"}):
            with self.assertRaises(PlaybackResolutionError):
                YouTubeMusicPlayback().resolve(
                    SourceIdentity(provider_id="youtube_music", external_id="abc123")
                )
            self.assertEqual(run.call_count, 1)

            with self.assertRaises(PlaybackResolutionError):
                YouTubeMusicPlayback().resolve(
                    SourceIdentity(provider_id="youtube_music", external_id="def456")
                )
            # Second call during cooldown fails fast without spawning yt-dlp again.
            self.assertEqual(run.call_count, 1)

    @patch("app.youtube.playback.time.sleep")
    @patch("app.youtube.playback.time.time", return_value=1000.0)
    @patch("app.youtube.playback.requests.get")
    @patch("app.youtube.playback.subprocess.run")
    def test_resolve_waits_until_available_at_before_probing(
        self,
        run,
        get,
        _now,
        sleep,
    ) -> None:
        run.return_value = subprocess.CompletedProcess(
            args=["yt-dlp"],
            returncode=0,
            stdout=json.dumps(
                {
                    "url": "https://media.example.test/audio",
                    "acodec": "mp4a.40.2",
                    "requested_downloads": [{"available_at": 1005.0}],
                }
            ),
            stderr="",
        )
        get.return_value.__enter__.return_value.status_code = 206

        resolved = YouTubeMusicPlayback().resolve(
            SourceIdentity(provider_id="youtube_music", external_id="abc123")
        )

        self.assertEqual(str(resolved.url), "https://media.example.test/audio")
        sleep.assert_called_once_with(5.0)
