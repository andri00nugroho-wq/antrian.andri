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


@pytest.mark.asyncio
async def test_superadmin_tv_video_ingests_external_url_without_transcode(client, clean_db, monkeypatch, tmp_path) -> None:
    from conftest import use_user

    from app.api.routes import media as media_routes
    from app.config import get_settings
    from app.database import SessionLocal
    from app.models import MediaAsset, User, UserRole

    settings = get_settings()
    monkeypatch.setattr(settings, "media_dir", str(tmp_path))
    monkeypatch.setattr(settings, "s3_endpoint", "")
    monkeypatch.setattr(settings, "s3_bucket", "")

    mp4_bytes = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomav01mp41"

    class FakeStreamResponse:
        status_code = 200
        headers = {"Content-Type": "video/mp4", "Content-Length": str(len(mp4_bytes))}

        async def __aenter__(self):
            return self

        async def __aexit__(self, *args):
            return False

        async def aiter_bytes(self, _chunk_size):
            yield mp4_bytes

    class FakeAsyncClient:
        def __init__(self, *args, **kwargs):
            pass

        async def __aenter__(self):
            return self

        async def __aexit__(self, *args):
            return False

        def stream(self, method, url):
            assert method == "GET"
            assert url == "https://93.184.216.34/promo-av1.mp4"
            return FakeStreamResponse()

    monkeypatch.setattr(media_routes.httpx, "AsyncClient", FakeAsyncClient)

    async with SessionLocal() as db:
        superadmin = User(
            name="Superadmin",
            email="superadmin@example.com",
            password_hash="unused",
            role=UserRole.SUPERADMIN,
            active=True,
        )
        db.add(superadmin)
        await db.commit()
        await db.refresh(superadmin)

    use_user(superadmin)

    bad = await client.put(
        "/api/superadmin/tv-video",
        json={"enabled": True, "url": "https://127.0.0.1/internal.mp4", "title": "Internal"},
    )
    assert bad.status_code == 422

    res = await client.put(
        "/api/superadmin/tv-video",
        json={"enabled": True, "url": "https://93.184.216.34/promo-av1.mp4", "title": "Promo AV1"},
    )
    assert res.status_code == 200, res.text
    saved_url = res.json()["url"]
    assert saved_url.startswith("/api/media/")
    filename = saved_url.removeprefix("/api/media/")
    assert (tmp_path / filename).read_bytes() == mp4_bytes

    async with SessionLocal() as db:
        asset = await db.get(MediaAsset, filename)
        assert asset is not None
        assert asset.transcode_status == "ready"
        assert asset.playback_filename == filename
