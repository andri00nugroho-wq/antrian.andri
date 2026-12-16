from __future__ import annotations

import pytest

from app.api.routes import display as display_routes


@pytest.mark.asyncio
async def test_display_tts_uses_edge_tts_and_caches(client, monkeypatch) -> None:
    display_routes._tts_cache.clear()
    calls: list[str] = []

    async def fake_edge(text: str) -> bytes:
        calls.append(text)
        return b"ID3-edge-audio"

    monkeypatch.setattr(display_routes, "_synthesize_edge_tts_mp3", fake_edge)

    res1 = await client.get("/api/display/tts", params={"text": "Nomor antrian A001"})
    assert res1.status_code == 200
    assert res1.headers["content-type"].startswith("audio/mpeg")
    assert res1.content == b"ID3-edge-audio"

    res2 = await client.get("/api/display/tts", params={"text": "Nomor antrian A001"})
    assert res2.status_code == 200
    assert res2.content == b"ID3-edge-audio"
    assert calls == ["Nomor antrian A001"]


@pytest.mark.asyncio
async def test_display_tts_falls_back_to_gtts_when_edge_fails(client, monkeypatch) -> None:
    display_routes._tts_cache.clear()

    async def failing_edge(_text: str) -> bytes:
        raise RuntimeError("edge unavailable")

    monkeypatch.setattr(display_routes, "_synthesize_edge_tts_mp3", failing_edge)
    monkeypatch.setattr(display_routes, "_synthesize_gtts_mp3", lambda _text: b"ID3-gtts-fallback")

    res = await client.get("/api/display/tts", params={"text": "Silakan ke Loket 1"})
    assert res.status_code == 200
    assert res.content == b"ID3-gtts-fallback"
