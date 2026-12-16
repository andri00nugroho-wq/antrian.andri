from __future__ import annotations

import pytest
from conftest import use_user


@pytest.mark.asyncio
async def test_recall_is_capped_at_three_calls(client, clean_db) -> None:
    use_user(clean_db.staff)
    created = await client.post("/api/tickets/backup", json={"service_id": str(clean_db.services["A"].id)})
    assert created.status_code == 201
    ticket_id = created.json()["id"]

    called = await client.post(f"/api/counters/{clean_db.counter_a.id}/call-next")
    assert called.status_code == 200
    assert called.json()["ticket"]["call_count"] == 1

    r2 = await client.post(f"/api/tickets/{ticket_id}/recall")
    assert r2.status_code == 200
    assert r2.json()["ticket"]["call_count"] == 2

    r3 = await client.post(f"/api/tickets/{ticket_id}/recall")
    assert r3.status_code == 200
    assert r3.json()["ticket"]["call_count"] == 3

    r4 = await client.post(f"/api/tickets/{ticket_id}/recall")
    assert r4.status_code == 409
    assert "3 kali" in r4.json()["detail"]


@pytest.mark.asyncio
async def test_paused_counter_blocks_all_service_actions_until_resumed(client, clean_db) -> None:
    use_user(clean_db.staff)
    created = await client.post("/api/tickets/backup", json={"service_id": str(clean_db.services["A"].id)})
    assert created.status_code == 201
    ticket_id = created.json()["id"]

    paused = await client.post(f"/api/counters/{clean_db.counter_a.id}/pause", json={"paused": True})
    assert paused.status_code == 200
    assert paused.json()["paused"] is True

    call_blocked = await client.post(f"/api/counters/{clean_db.counter_a.id}/call-next")
    assert call_blocked.status_code == 409

    resumed = await client.post(f"/api/counters/{clean_db.counter_a.id}/pause", json={"paused": False})
    assert resumed.status_code == 200
    assert resumed.json()["paused"] is False

    called = await client.post(f"/api/counters/{clean_db.counter_a.id}/call-next")
    assert called.status_code == 200

    paused_again = await client.post(f"/api/counters/{clean_db.counter_a.id}/pause", json={"paused": True})
    assert paused_again.status_code == 200

    recall_blocked = await client.post(f"/api/tickets/{ticket_id}/recall")
    assert recall_blocked.status_code == 409

    resumed_again = await client.post(f"/api/counters/{clean_db.counter_a.id}/pause", json={"paused": False})
    assert resumed_again.status_code == 200
    assert resumed_again.json()["paused"] is False

    recall_ok = await client.post(f"/api/tickets/{ticket_id}/recall")
    assert recall_ok.status_code == 200
