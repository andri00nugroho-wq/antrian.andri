from __future__ import annotations

import re
from urllib.parse import parse_qs, urlsplit

_YOUTUBE_HOSTS = frozenset(
    {
        "youtube.com",
        "www.youtube.com",
        "m.youtube.com",
        "music.youtube.com",
        "youtube-nocookie.com",
        "www.youtube-nocookie.com",
        "youtu.be",
        "www.youtu.be",
    }
)
_VIDEO_ID_PATTERN = re.compile(r"[A-Za-z0-9_-]{11}")


def is_youtube_host(value: str) -> bool:
    try:
        hostname = urlsplit(value).hostname
    except ValueError:
        return False
    return bool(hostname and hostname.lower().rstrip(".") in _YOUTUBE_HOSTS)


def normalize_youtube_url(value: str) -> str | None:
    try:
        parsed = urlsplit(value)
        hostname = (parsed.hostname or "").lower().rstrip(".")
        port = parsed.port
    except ValueError:
        return None
    if (
        parsed.scheme != "https"
        or hostname not in _YOUTUBE_HOSTS
        or parsed.username
        or parsed.password
        or port not in {None, 443}
    ):
        return None

    segments = [segment for segment in parsed.path.split("/") if segment]
    video_id = ""
    if hostname in {"youtu.be", "www.youtu.be"}:
        video_id = segments[0] if segments else ""
    elif parsed.path.rstrip("/") == "/watch":
        video_id = (parse_qs(parsed.query).get("v") or [""])[0]
    elif len(segments) >= 2 and segments[0] in {"embed", "shorts", "live"}:
        video_id = segments[1]

    if not _VIDEO_ID_PATTERN.fullmatch(video_id):
        return None
    return f"https://www.youtube.com/watch?v={video_id}"
