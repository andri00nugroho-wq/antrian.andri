from __future__ import annotations

import pytest

from app.api.routes import display as display_routes


@pytest.mark.asyncio
async def test_display_tts_returns_gtts_audio(client, monkeypatch) -> None:
    monkeypatch.setattr(display_routes, "_synthesize_tts_mp3", lambda _text: b"ID3-gtts-audio")

    res = await client.get("/api/display/tts", params={"text": "Nomor antrian A001"})
    assert res.status_code == 200
    assert res.headers["content-type"].startswith("audio/mpeg")
    assert res.content == b"ID3-gtts-audio"
