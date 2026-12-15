import uuid

import httpx
import pytest
from pydantic import SecretStr
from sqlalchemy import select

from app.config import get_settings
from app.database import SessionLocal
from app.models import ActivityLog, Branch, Counter, Setting, User
from app.services import monitor_cs


def _configure_monitor_cs(monkeypatch) -> None:
    settings = get_settings()
    monkeypatch.setattr(settings, "monitor_cs_enabled", True)
    monkeypatch.setattr(settings, "monitor_cs_api_base_url", "https://monitor-cs.test/api/antrian/v1")
    monkeypatch.setattr(settings, "monitor_cs_api_key", SecretStr("test-api-key"))


@pytest.mark.asyncio
async def test_staff_login_verifies_via_monitor_cs_and_never_stores_pin(client, clean_db, monkeypatch) -> None:
    _configure_monitor_cs(monkeypatch)
    staff_uuid = str(uuid.uuid4())

    async with SessionLocal() as db:
        branch = Branch(
            code="CENGKARENG",
            name="RAJA EMAS - CENGKARENG",
            gold_karat_region="jawa",
            gold_buyback_region="jawa",
            active=True,
        )
        db.add(branch)
        await db.flush()
        counter = Counter(branch_id=branch.id, name="Counter 1", active=True)
        db.add(counter)
        await db.flush()
        db.add(
            Setting(
                key=monitor_cs._MONITOR_COUNTERS_KEY,
                value={
                    "by_local_id": {
                        str(counter.id): {
                            "ext_counter_id": str(uuid.uuid4()),
                            "local_counter_id": str(counter.id),
                            "branch_id": str(branch.id),
                            "staff_id": staff_uuid,
                            "staff_name": "CS SATU",
                        }
                    }
                },
            )
        )
        await db.commit()
        expected_counter_id = counter.id

    captured: dict = {}

    class FakeAsyncClient:
        def __init__(self, *args, **kwargs):
            pass

        async def __aenter__(self):
            return self

        async def __aexit__(self, *args):
            return False

        async def post(self, url, headers=None, json=None):
            captured["url"] = url
            captured["headers"] = headers
            captured["json"] = json
            return httpx.Response(
                200,
                json={
                    "valid": True,
                    "staff": {
                        "id": staff_uuid,
                        "crm_cs_id": 412,
                        "username": "cs.cengkareng",
                        "name": "CS SATU",
                        "role": "cs",
                        "demo": False,
                    },
                    "branch": {
                        "id": str(uuid.uuid4()),
                        "crm_outlet_id": 17,
                        "code": "CENGKARENG",
                        "name": "RAJA EMAS - CENGKARENG",
                    },
                },
            )

    monkeypatch.setattr(monitor_cs.httpx, "AsyncClient", FakeAsyncClient)

    res = await client.post(
        "/api/auth/staff-login",
        json={"username": "cs.cengkareng", "pin": "654321", "branch": "CENGKARENG"},
    )
    assert res.status_code == 200, res.text
    body = res.json()
    assert body["user"]["name"] == "CS SATU"
    assert body["user"]["role"] == "staff"
    assert body["user"]["counter_id"] == str(expected_counter_id)
    assert captured["url"] == "https://monitor-cs.test/api/antrian/v1/staff/verify"
    assert captured["headers"]["Authorization"] == "Bearer test-api-key"
    assert captured["json"] == {"username": "cs.cengkareng", "pin": "654321", "branch": "CENGKARENG"}

    me = await client.get("/api/auth/me", headers={"Authorization": f"Bearer {body['access_token']}"})
    assert me.status_code == 200
    assert me.json()["id"] == staff_uuid

    async with SessionLocal() as db:
        saved = await db.get(User, uuid.UUID(staff_uuid))
        assert saved is None
        logs = (await db.execute(select(ActivityLog).where(ActivityLog.action == "auth.staff_login"))).scalars().all()
        assert len(logs) == 1
        assert "654321" not in str(logs[0].metadata_)
        assert "654321" not in logs[0].summary


@pytest.mark.asyncio
@pytest.mark.parametrize(
    ("status_code", "error_code", "expected_status"),
    [
        (401, "invalid_credentials", 401),
        (403, "account_inactive", 403),
        (403, "wrong_branch", 403),
        (429, "too_many_attempts", 429),
    ],
)
async def test_staff_login_propagates_monitor_cs_errors(
    client,
    clean_db,
    monkeypatch,
    status_code: int,
    error_code: str,
    expected_status: int,
) -> None:
    _configure_monitor_cs(monkeypatch)

    class FakeErrorClient:
        def __init__(self, *args, **kwargs):
            pass

        async def __aenter__(self):
            return self

        async def __aexit__(self, *args):
            return False

        async def post(self, url, headers=None, json=None):
            return httpx.Response(
                status_code,
                json={"error": {"code": error_code, "message": f"Error {error_code}"}},
            )

    monkeypatch.setattr(monitor_cs.httpx, "AsyncClient", FakeErrorClient)

    res = await client.post(
        "/api/auth/staff-login",
        json={"username": "cs.salah", "pin": "000000"},
    )
    assert res.status_code == expected_status


@pytest.mark.asyncio
async def test_monitor_cs_staff_can_authorize_counter_websocket(client, clean_db, monkeypatch) -> None:
    from app.api.routes.realtime import counter_user_for_channel, counter_user_is_authorized

    _configure_monitor_cs(monkeypatch)
    staff_uuid = str(uuid.uuid4())

    async with SessionLocal() as db:
        branch = Branch(
            code="CENGKARENG",
            name="RAJA EMAS - CENGKARENG",
            gold_karat_region="jawa",
            gold_buyback_region="jawa",
            active=True,
        )
        db.add(branch)
        await db.flush()
        counter1 = Counter(branch_id=branch.id, name="Counter 1", active=True)
        counter2 = Counter(branch_id=branch.id, name="Counter 2", active=True)
        db.add_all([counter1, counter2])
        await db.flush()
        db.add(
            Setting(
                key=monitor_cs._MONITOR_COUNTERS_KEY,
                value={
                    "by_local_id": {
                        str(counter1.id): {
                            "ext_counter_id": str(uuid.uuid4()),
                            "local_counter_id": str(counter1.id),
                            "branch_id": str(branch.id),
                            "staff_id": staff_uuid,
                            "staff_name": "CS SATU",
                        }
                    }
                },
            )
        )
        await db.commit()
        c1_id = counter1.id
        c2_id = counter2.id

    class FakeAsyncClient:
        def __init__(self, *args, **kwargs):
            pass

        async def __aenter__(self):
            return self

        async def __aexit__(self, *args):
            return False

        async def post(self, url, headers=None, json=None):
            return httpx.Response(
                200,
                json={
                    "valid": True,
                    "staff": {"id": staff_uuid, "username": "cs.cengkareng", "name": "CS SATU", "role": "cs"},
                    "branch": {"id": str(uuid.uuid4()), "code": "CENGKARENG", "name": "RAJA EMAS - CENGKARENG"},
                },
            )

    monkeypatch.setattr(monitor_cs.httpx, "AsyncClient", FakeAsyncClient)

    login_res = await client.post(
        "/api/auth/staff-login",
        json={"username": "cs.cengkareng", "pin": "654321", "branch": "CENGKARENG"},
    )
    assert login_res.status_code == 200
    access_token = login_res.json()["access_token"]

    ticket_res = await client.post(
        "/api/realtime/ticket",
        json={"channel": f"counter.{c1_id}"},
        headers={"Authorization": f"Bearer {access_token}"},
    )
    assert ticket_res.status_code == 200, ticket_res.text
    ws_ticket = ticket_res.json()["ticket"]

    ws_user = await counter_user_for_channel(f"counter.{c1_id}", ws_ticket)
    assert ws_user is not None
    assert str(ws_user.id) == staff_uuid
    assert await counter_user_is_authorized(ws_user, f"counter.{c1_id}") is True
    assert await counter_user_for_channel(f"counter.{c2_id}", ws_ticket) is None
