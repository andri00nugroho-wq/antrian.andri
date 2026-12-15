from __future__ import annotations

import pytest
from conftest import use_user

from app.services.rate_limit import policy_for
from app.services.realtime import hub


class FakeRedis:
    def __init__(self, result: list[int]) -> None:
        self.result = result
        self.arguments = None

    async def eval(self, *arguments) -> list[int]:
        self.arguments = arguments
        return self.result


def test_video_playback_lease_has_a_separate_rate_limit() -> None:
    policy = policy_for("POST", "/api/display/video-playback")

    assert policy is not None
    assert policy.category == "tv-video-playback"
    assert policy.limit == 1800
    assert policy.window_seconds == 60


@pytest.mark.asyncio
async def test_display_video_playback_reports_queue_position(client, clean_db, monkeypatch) -> None:
    redis_client = FakeRedis([0, 2])
    monkeypatch.setattr(hub, "redis", redis_client)
    use_user(clean_db.staff)

    response = await client.post(
        "/api/display/video-playback",
        params={"branch": clean_db.branch.code},
        json={"client_id": "4df8a3d8-6e91-44ef-a2db-5f6c0a76ee5e", "action": "acquire"},
    )

    assert response.status_code == 200
    assert response.json() == {"granted": False, "position": 2}
    assert redis_client.arguments is not None
    assert redis_client.arguments[1] == 4
    assert "antrian:{tv-video}:lease" in redis_client.arguments


@pytest.mark.asyncio
async def test_display_video_playback_fails_closed_without_redis(client, clean_db, monkeypatch) -> None:
    monkeypatch.setattr(hub, "redis", None)
    use_user(clean_db.staff)

    response = await client.post(
        "/api/display/video-playback",
        params={"branch": clean_db.branch.code},
        json={"client_id": "4df8a3d8-6e91-44ef-a2db-5f6c0a76ee5e", "action": "acquire"},
    )

    assert response.status_code == 503
    assert response.json()["detail"] == "Pengatur giliran video belum tersedia"
