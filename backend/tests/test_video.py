import pytest

from app.services.video import normalize_youtube_url

VIDEO_ID = "AbCdEfGhI_1"
CANONICAL_URL = f"https://www.youtube.com/watch?v={VIDEO_ID}"


@pytest.mark.parametrize(
    "url",
    [
        CANONICAL_URL,
        f"https://youtu.be/{VIDEO_ID}?si=share-token",
        f"https://m.youtube.com/watch?v={VIDEO_ID}&t=30",
        f"https://www.youtube.com/shorts/{VIDEO_ID}",
        f"https://youtube.com/embed/{VIDEO_ID}",
        f"https://www.youtube-nocookie.com/embed/{VIDEO_ID}",
    ],
)
def test_normalize_youtube_url(url: str) -> None:
    assert normalize_youtube_url(url) == CANONICAL_URL


@pytest.mark.parametrize(
    "url",
    [
        f"http://youtu.be/{VIDEO_ID}",
        "https://www.youtube.com/channel/UCexample",
        f"https://www.youtube.com.evil.example/watch?v={VIDEO_ID}",
        f"https://user@www.youtube.com/watch?v={VIDEO_ID}",
        f"https://www.youtube.com:444/watch?v={VIDEO_ID}",
        "javascript:alert(1)",
    ],
)
def test_reject_unsupported_youtube_url(url: str) -> None:
    assert normalize_youtube_url(url) is None
