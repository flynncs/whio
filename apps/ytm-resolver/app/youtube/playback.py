import hashlib
import logging
import os
import shutil
import subprocess
import tempfile
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor, as_completed
from urllib.parse import parse_qs, urlsplit

import requests
from pydantic import AnyUrl, BaseModel, ConfigDict, Field

from app.errors import (
    PlaybackResolutionError,
    ProviderUnavailableError,
    UnsupportedProviderError,
)
from app.generated.resolver_v1 import (
    MediaMetadata,
    PlaybackResolveResponse,
    SourceIdentity,
)

logger = logging.getLogger("uvicorn.error").getChild(__name__)

_AUDIO_FORMATS = ("bestaudio[ext=m4a]/bestaudio",)
_RESOLUTION_PASSES = 2
_RETRY_DELAY_SECONDS = 0.2
_COOKIES_FILE_ENV = "WHIO_YTM_COOKIES_FILE"
_PLAYBACK_CONCURRENCY_ENV = "WHIO_YTM_PLAYBACK_CONCURRENCY"
_DEFAULT_PLAYBACK_CONCURRENCY = 2
_BOTGATE_COOLDOWN_ENV = "WHIO_YTM_BOTGATE_COOLDOWN_SECONDS"
_DEFAULT_BOTGATE_COOLDOWN_SECONDS = 60.0
_COOKIE_FALLBACK_ENV = "WHIO_YTM_COOKIE_FALLBACK_SECONDS"
_DEFAULT_COOKIE_FALLBACK_SECONDS = 1800.0
_MAX_AVAILABLE_AT_WAIT_SECONDS = 15.0
_MAX_STDERR_DETAIL_CHARS = 240
_BOTGATE_MARKERS = (
    "sign in to confirm",
    "too many requests",
    "http error 429",
)


def _parse_playback_concurrency() -> int:
    raw = os.getenv(_PLAYBACK_CONCURRENCY_ENV, "").strip()
    if not raw:
        return _DEFAULT_PLAYBACK_CONCURRENCY
    try:
        return max(1, int(raw))
    except ValueError:
        logger.warning(
            "invalid %s value %r; falling back to %s",
            _PLAYBACK_CONCURRENCY_ENV,
            raw,
            _DEFAULT_PLAYBACK_CONCURRENCY,
        )
        return _DEFAULT_PLAYBACK_CONCURRENCY


def _botgate_cooldown_seconds() -> float:
    raw = os.getenv(_BOTGATE_COOLDOWN_ENV, "").strip()
    if not raw:
        return _DEFAULT_BOTGATE_COOLDOWN_SECONDS
    try:
        return max(0.0, float(raw))
    except ValueError:
        return _DEFAULT_BOTGATE_COOLDOWN_SECONDS


def _cookie_fallback_seconds() -> float:
    raw = os.getenv(_COOKIE_FALLBACK_ENV, "").strip()
    if not raw:
        return _DEFAULT_COOKIE_FALLBACK_SECONDS
    try:
        return max(0.0, float(raw))
    except ValueError:
        return _DEFAULT_COOKIE_FALLBACK_SECONDS


_PLAYBACK_SEMAPHORE = threading.BoundedSemaphore(_parse_playback_concurrency())
_BOTGATE_LOCK = threading.Lock()
_BOTGATE_UNTIL = 0.0
_COOKIE_FALLBACK_UNTIL = 0.0


def _botgate_remaining_seconds() -> float:
    with _BOTGATE_LOCK:
        remaining = _BOTGATE_UNTIL - time.monotonic()
    return remaining if remaining > 0.0 else 0.0


def _cookie_fallback_active() -> bool:
    with _BOTGATE_LOCK:
        return time.monotonic() < _COOKIE_FALLBACK_UNTIL


def _enable_cookie_fallback() -> float:
    window = _cookie_fallback_seconds()
    until = time.monotonic() + window
    with _BOTGATE_LOCK:
        global _COOKIE_FALLBACK_UNTIL
        if until > _COOKIE_FALLBACK_UNTIL:
            _COOKIE_FALLBACK_UNTIL = until
    return window


def _trip_botgate_cooldown() -> float:
    cooldown = _botgate_cooldown_seconds()
    if cooldown <= 0.0:
        return 0.0
    until = time.monotonic() + cooldown
    with _BOTGATE_LOCK:
        global _BOTGATE_UNTIL
        if until > _BOTGATE_UNTIL:
            _BOTGATE_UNTIL = until
    return cooldown


def _is_botgate_detail(detail: str) -> bool:
    lowered = detail.lower()
    return any(marker in lowered for marker in _BOTGATE_MARKERS)


class YtDlpDownloadEntry(BaseModel):
    model_config = ConfigDict(extra="ignore")

    available_at: float | None = None


class YtDlpAudioPayload(BaseModel):
    model_config = ConfigDict(extra="ignore")

    url: AnyUrl
    http_headers: dict[str, str] = Field(default_factory=dict)
    acodec: str | None = None
    abr: float | None = None
    duration: float | None = None
    format_id: str | None = None
    ext: str | None = None
    available_at: float | None = None
    requested_downloads: list[YtDlpDownloadEntry] = Field(default_factory=list)

    def effective_available_at(self) -> float | None:
        if self.available_at is not None:
            return self.available_at
        for entry in self.requested_downloads:
            if entry.available_at is not None:
                return entry.available_at
        return None


def _configured_cookies_file() -> Path | None:
    raw = os.getenv(_COOKIES_FILE_ENV, "").strip()
    return Path(raw) if raw else None


def _available_cookies_file() -> Path | None:
    source = _configured_cookies_file()
    if source is None:
        return None
    if not source.is_file():
        logger.warning("configured cookies file does not exist path=%s", source)
        return None
    return source


@contextmanager
def _ephemeral_cookies_copy(use_cookies: bool) -> Iterator[str | None]:
    """Copy a configured cookies file into a per-call temp file so yt-dlp can
    safely write back on exit even when the source file is mounted read-only or
    shared across concurrent resolves."""
    if not use_cookies:
        yield None
        return

    source = _available_cookies_file()
    if source is None:
        yield None
        return

    temp_path: str | None = None
    try:
        with tempfile.NamedTemporaryFile(
            prefix="whio-ytm-cookies-",
            suffix=".txt",
            delete=False,
        ) as temp_file:
            temp_path = temp_file.name
            with source.open("rb") as src_file:
                shutil.copyfileobj(src_file, temp_file)
        yield temp_path
    finally:
        if temp_path is not None:
            try:
                os.unlink(temp_path)
            except OSError:
                pass


def _summarize_stderr(stderr: str | bytes | None) -> str:
    if not stderr:
        return "none"
    text = (
        stderr.decode("utf-8", errors="replace")
        if isinstance(stderr, bytes)
        else stderr
    )
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    if not lines:
        return "none"
    error_lines = [line for line in lines if line.startswith("ERROR:")]
    detail = error_lines[-1] if error_lines else lines[-1]
    if len(detail) > _MAX_STDERR_DETAIL_CHARS:
        return detail[: _MAX_STDERR_DETAIL_CHARS - 3] + "..."
    return detail


def _extract_audio(
    video_id: str,
    audio_format: str,
    *,
    use_cookies: bool = False,
) -> YtDlpAudioPayload:
    with _ephemeral_cookies_copy(use_cookies) as cookies_path:
        command = [
            "yt-dlp",
            "--ignore-config",
            "--no-playlist",
            "--format",
            audio_format,
            "--dump-single-json",
        ]
        if cookies_path is not None:
            command.extend(["--cookies", cookies_path])
        command.append(f"https://www.youtube.com/watch?v={video_id}")

        with _PLAYBACK_SEMAPHORE:
            result = subprocess.run(
                command,
                capture_output=True,
                text=True,
                check=True,
                timeout=30,
            )
    return YtDlpAudioPayload.model_validate_json(result.stdout)


def _stream_status(payload: YtDlpAudioPayload) -> int:
    headers = {**payload.http_headers, "Range": "bytes=0-"}

    with requests.get(
        str(payload.url),
        headers=headers,
        stream=True,
        allow_redirects=True,
        timeout=(5, 10),
    ) as response:
        return response.status_code


def _playback_response(payload: YtDlpAudioPayload) -> PlaybackResolveResponse:
    duration_ms = (
        round(payload.duration * 1000) if payload.duration is not None else None
    )
    return PlaybackResolveResponse(
        url=payload.url,
        headers=payload.http_headers,
        media=MediaMetadata(
            codec=payload.acodec,
            bitrate_kbps=payload.abr,
            duration_ms=duration_ms,
            content_type=None,
            content_length_bytes=None,
        ),
    )


def _is_retryable_status(status_code: int) -> bool:
    return status_code in (403, 429) or status_code >= 500


def _media_url_log_fields(
    payload: YtDlpAudioPayload,
) -> tuple[str, str, str, str, str]:
    url = str(payload.url)
    parsed = urlsplit(url)
    query = parse_qs(parsed.query)

    return (
        parsed.hostname or "unknown",
        query.get("c", ["unknown"])[0],
        query.get("mn", ["unknown"])[0],
        query.get("expire", ["unknown"])[0],
        hashlib.sha256(url.encode()).hexdigest()[:12],
    )


def _wait_until_available(payload: YtDlpAudioPayload) -> None:
    available_at = payload.effective_available_at()
    if available_at is None:
        return
    delay = available_at - time.time()
    if delay <= 0.0:
        return
    bounded = min(delay, _MAX_AVAILABLE_AT_WAIT_SECONDS)
    logger.info(
        "waiting for media URL availability delay_s=%.2f",
        bounded,
    )
    time.sleep(bounded)


def _resolve_candidate(
    video_id: str,
    audio_format: str,
    use_cookies: bool = False,
) -> tuple[YtDlpAudioPayload, int]:
    payload = _extract_audio(video_id, audio_format, use_cookies=use_cookies)
    _wait_until_available(payload)
    return payload, _stream_status(payload)


def _resolve_audio(video_id: str) -> PlaybackResolveResponse:
    remaining = _botgate_remaining_seconds()
    if remaining > 0.0:
        logger.warning(
            "playback resolution paused during botgate cooldown remaining_s=%.1f",
            remaining,
        )
        raise PlaybackResolutionError("Playback could not be resolved")

    last_error: Exception | None = None
    unavailable_error: subprocess.TimeoutExpired | FileNotFoundError | None = None
    use_cookies = _cookie_fallback_active()

    for resolution_pass in range(1, _RESOLUTION_PASSES + 1):
        retryable_failure = False
        switched_to_cookies = False

        logger.info(
            "resolving audio format candidates pass=%s candidates=%s cookies=%s",
            resolution_pass,
            len(_AUDIO_FORMATS),
            use_cookies,
        )
        executor = ThreadPoolExecutor(
            max_workers=len(_AUDIO_FORMATS),
            thread_name_prefix="yt-dlp",
        )
        futures = {
            executor.submit(
                _resolve_candidate, video_id, audio_format, use_cookies
            ): audio_format
            for audio_format in _AUDIO_FORMATS
        }

        try:
            for future in as_completed(futures):
                audio_format = futures[future]
                try:
                    payload, status_code = future.result()
                except subprocess.CalledProcessError as error:
                    last_error = error
                    detail = _summarize_stderr(error.stderr)
                    if _is_botgate_detail(detail):
                        if not use_cookies and _available_cookies_file() is not None:
                            window = _enable_cookie_fallback()
                            use_cookies = True
                            switched_to_cookies = True
                            retryable_failure = True
                            logger.warning(
                                "cookie-less resolve hit botgate; switching to cookies "
                                "fallback pass=%s window_s=%.0f detail=%s",
                                resolution_pass,
                                window,
                                detail,
                            )
                        else:
                            cooldown = _trip_botgate_cooldown()
                            logger.warning(
                                "audio format blocked by upstream botgate pass=%s "
                                "candidate=%s cookies=%s cooldown_s=%.1f detail=%s",
                                resolution_pass,
                                audio_format,
                                use_cookies,
                                cooldown,
                                detail,
                            )
                    else:
                        logger.warning(
                            "audio format could not be resolved pass=%s candidate=%s "
                            "error_type=%s detail=%s",
                            resolution_pass,
                            audio_format,
                            type(error).__name__,
                            detail,
                        )
                    continue
                except (subprocess.TimeoutExpired, FileNotFoundError) as error:
                    unavailable_error = error
                    logger.warning(
                        "audio format provider unavailable pass=%s candidate=%s "
                        "error_type=%s",
                        resolution_pass,
                        audio_format,
                        type(error).__name__,
                    )
                    continue
                except requests.RequestException as error:
                    last_error = error
                    retryable_failure = True
                    logger.warning(
                        "audio format validation failed pass=%s candidate=%s "
                        "error_type=%s",
                        resolution_pass,
                        audio_format,
                        type(error).__name__,
                    )
                    continue

                media_host, client, cdn, expires, url_id = _media_url_log_fields(
                    payload
                )
                if status_code in (200, 206):
                    logger.info(
                        "selected audio format pass=%s candidate=%s format_id=%s "
                        "container=%s codec=%s bitrate_kbps=%s media_host=%s "
                        "client=%s cdn=%s expires=%s url_id=%s",
                        resolution_pass,
                        audio_format,
                        payload.format_id,
                        payload.ext,
                        payload.acodec,
                        payload.abr,
                        media_host,
                        client,
                        cdn,
                        expires,
                        url_id,
                    )
                    return _playback_response(payload)

                retryable_failure |= _is_retryable_status(status_code)
                logger.warning(
                    "resolved media URL was rejected pass=%s candidate=%s "
                    "format_id=%s container=%s codec=%s bitrate_kbps=%s "
                    "status=%s media_host=%s client=%s cdn=%s expires=%s "
                    "url_id=%s",
                    resolution_pass,
                    audio_format,
                    payload.format_id,
                    payload.ext,
                    payload.acodec,
                    payload.abr,
                    status_code,
                    media_host,
                    client,
                    cdn,
                    expires,
                    url_id,
                )
        finally:
            executor.shutdown(wait=False, cancel_futures=True)

        if resolution_pass < _RESOLUTION_PASSES and retryable_failure:
            if switched_to_cookies:
                continue
            logger.warning(
                "all media URLs were rejected; retrying resolution next_pass=%s "
                "delay_ms=%s",
                resolution_pass + 1,
                round(_RETRY_DELAY_SECONDS * 1000),
            )
            time.sleep(_RETRY_DELAY_SECONDS)
            continue

        break

    if unavailable_error is not None:
        raise unavailable_error

    raise PlaybackResolutionError("Playback could not be resolved") from last_error


class YouTubeMusicPlayback:
    def resolve(
        self,
        source: SourceIdentity,
    ) -> PlaybackResolveResponse:
        if source.provider_id != "youtube_music":
            raise UnsupportedProviderError(source.provider_id)

        try:
            return _resolve_audio(source.external_id)
        except (subprocess.TimeoutExpired, FileNotFoundError) as error:
            raise ProviderUnavailableError(
                "The provider is temporarily unavailable"
            ) from error
