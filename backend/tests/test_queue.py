import hashlib
import hmac
import json
import uuid
from datetime import timedelta

import pytest
from conftest import use_user
from sqlalchemy import select

from app.database import SessionLocal
from app.models import Ticket, TicketStatus
from app.services.jobs import claim_next_job, complete_job
from app.services.queue_service import business_today
from app.services.realtime import hub
from app.state_machine import utcnow
from app.worker import process_job


def signed_webhook_headers(payload: dict) -> dict[str, str]:
    body = json.dumps(payload, separators=(",", ":")).encode()
    signature = hmac.new(b"test-only-webhook-secret", body, hashlib.sha256).hexdigest()
    return {"Content-Type": "application/json", "X-Webhook-Signature": signature}


async def post_signed_webhook(client, payload: dict):
    body = json.dumps(payload, separators=(",", ":")).encode()
    return await client.post("/api/webhooks/apico-id", content=body, headers=signed_webhook_headers(payload))


async def process_next_job():
    while True:
        async with SessionLocal() as db:
            job = await claim_next_job(db)
            assert job is not None
            await process_job(db, job)
            await complete_job(db, job)
            if job.job_type != "realtime.publish":
                return job.job_type


async def process_realtime_jobs():
    while True:
        async with SessionLocal() as db:
            job = await claim_next_job(db)
            if job is None:
                return
            assert job.job_type == "realtime.publish"
            await process_job(db, job)
            await complete_job(db, job)


async def sample_gold_prices(**_kwargs):
    return {
        "diperbarui": "2026-11-26T14:52:46.078Z",
        "sumber": "langsung",
        "mata_uang": "IDR",
        "satuan": "gram",
        "tabel": {
            "karat": {
                "judul": "Harga per Karat",
                "kolom": ["produk", "harga"],
                "wilayah": [
                    {"id": "jawa", "nama": "Pulau Jawa", "harga": [{"produk": "K24*", "harga": 2115000, "harga_format": "Rp 2.115.000"}]},
                ],
            },
            "kami-beli": {"judul": "Harga Kami Beli", "kolom": ["produk", "kadar", "harga", "karat"], "wilayah": []},
        },
    }


@pytest.mark.asyncio
async def test_health_endpoint(client, monkeypatch):
    health = await client.get("/api/health")
    assert health.status_code == 503
    assert health.json()["database"] == "ok"
    class HealthyRedis:
        async def ping(self):
            return True

    monkeypatch.setattr(hub, "redis", HealthyRedis())
    health = await client.get("/api/health")
    assert health.status_code == 200


@pytest.mark.asyncio
async def test_backup_ticket_position_and_cancel(client, clean_db, monkeypatch):
    events: list[tuple[str, str]] = []

    async def capture(channel, event, _data):
        events.append((channel, event))

    monkeypatch.setattr(hub, "publish", capture)
    denied = await client.post("/api/tickets/backup", json={"service_id": str(clean_db.services["A"].id)})
    assert denied.status_code == 401
    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    first = await client.post("/api/tickets/backup", json={"service_id": str(service_id), "customer_name": "Cadangan"})
    second = await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    assert first.json()["ticket_code"] == "A-001"
    assert second.json()["ticket_code"] == "A-002"

    first_detail = await client.get(f"/api/tickets/{first.json()['token']}")
    second_detail = await client.get(f"/api/tickets/{second.json()['token']}")
    assert first_detail.json()["position"] == 1
    assert second_detail.json()["position"] == 2

    cancelled = await client.post(f"/api/tickets/{second.json()['token']}/cancel")
    assert cancelled.status_code == 200
    assert cancelled.json()["ticket"]["status"] == TicketStatus.CANCELLED.value
    duplicate = await client.post(f"/api/tickets/{second.json()['token']}/cancel")
    assert duplicate.status_code == 409
    await process_realtime_jobs()
    assert events.count(("display.PUSAT", "display.updated")) == 3


@pytest.mark.asyncio
async def test_counter_state_machine_and_recall(client, clean_db):
    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    counter_id = clean_db.counters["A"].id
    created = await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    ticket_id = created.json()["id"]

    called = await client.post(f"/api/counters/{counter_id}/call-next")
    assert called.status_code == 200
    assert called.json()["ticket"]["status"] == "called"
    assert called.json()["ticket"]["call_count"] == 1

    recalled = await client.post(f"/api/tickets/{ticket_id}/recall")
    assert recalled.status_code == 200
    assert recalled.json()["ticket"]["status"] == "called"
    assert recalled.json()["ticket"]["call_count"] == 2

    started = await client.post(f"/api/tickets/{ticket_id}/start")
    assert started.json()["ticket"]["status"] == "serving"
    finished = await client.post(f"/api/tickets/{ticket_id}/finish")
    assert finished.status_code == 200
    assert finished.json()["ticket"]["status"] == "completed"
    invalid = await client.post(f"/api/tickets/{ticket_id}/finish")
    assert invalid.status_code == 409


@pytest.mark.asyncio
async def test_service_counter_calls_lowest_queue_number_first(client, clean_db) -> None:
    use_user(clean_db.staff)
    now = utcnow()
    async with SessionLocal() as db:
        first = Ticket(
            branch_id=clean_db.branch.id,
            ticket_date=business_today(),
            service_id=clean_db.services["A"].id,
            queue_number=1,
            ticket_code="A-001",
            token=uuid.uuid4().hex,
            status=TicketStatus.WAITING,
            queued_at=now,
        )
        second = Ticket(
            branch_id=clean_db.branch.id,
            ticket_date=business_today(),
            service_id=clean_db.services["A"].id,
            queue_number=2,
            ticket_code="A-002",
            token=uuid.uuid4().hex,
            status=TicketStatus.WAITING,
            queued_at=now - timedelta(minutes=1),
        )
        db.add_all([first, second])
        await db.commit()
        first_id = first.id

    called = await client.post(f"/api/counters/{clean_db.counters['A'].id}/call-next")
    assert called.status_code == 200
    assert called.json()["ticket"]["id"] == str(first_id)


@pytest.mark.asyncio
async def test_display_payload_for_called_and_next_tickets(client, clean_db, monkeypatch):
    monkeypatch.setattr("app.services.queue_service.get_gold_prices", sample_gold_prices)
    events: list[tuple[str, str, dict]] = []

    async def capture(channel, event, data):
        events.append((channel, event, data))

    monkeypatch.setattr(hub, "publish", capture)
    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    counter_id = clean_db.counters["A"].id
    first = await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    second = await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    called = await client.post(f"/api/counters/{counter_id}/call-next")
    assert called.status_code == 200
    await process_realtime_jobs()

    display = await client.get("/api/display")
    assert display.status_code == 200
    payload = display.json()
    assert payload["called"][0]["ticket_code"] == first.json()["ticket_code"]
    assert payload["called"][0]["counter_name"] == "Loket 1"
    assert payload["next"][0]["ticket_code"] == second.json()["ticket_code"]
    assert payload["next"][0]["service_code"] == "A"
    assert any(channel == "display.PUSAT" and event == "display.updated" for channel, event, _ in events)

    skipped = await client.post(f"/api/tickets/{first.json()['id']}/skip")
    assert skipped.status_code == 200
    await process_realtime_jobs()
    assert any(
        channel == "display.PUSAT" and event == "display.updated" and data.get("status") == "skipped"
        for channel, event, data in events
    )


@pytest.mark.asyncio
async def test_display_serving_video_and_prices(client, clean_db, monkeypatch):
    monkeypatch.setattr("app.services.queue_service.get_gold_prices", sample_gold_prices)
    monkeypatch.setattr("app.api.routes.prices.get_gold_prices", sample_gold_prices)
    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    counter_id = clean_db.counters["A"].id
    created = await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    called = await client.post(f"/api/counters/{counter_id}/call-next")
    started = await client.post(f"/api/tickets/{created.json()['id']}/start")
    assert started.status_code == 200

    use_user(clean_db.admin)
    invalid = await client.put(
        "/api/admin/settings",
        json={"settings": {"tv_video_enabled": True, "tv_video_url": "javascript:alert(1)"}},
    )
    assert invalid.status_code == 422
    saved = await client.put(
        "/api/admin/settings",
        json={
            "settings": {
                "tv_video_enabled": True,
                "tv_video_url": "https://example.com/video.mp4",
                "tv_video_title": "Video informasi",
            }
        },
    )
    assert saved.status_code == 200

    display = await client.get("/api/display")
    assert display.status_code == 200
    payload = display.json()
    assert payload["serving"][0]["ticket_code"] == called.json()["ticket"]["ticket_code"]
    assert payload["serving"][0]["counter_name"] == "Loket 1"
    assert payload["tv_video"] == {"enabled": True, "url": "https://example.com/video.mp4", "title": "Video informasi"}
    assert [region["nama"] for region in payload["gold_prices"]["tabel"]["karat"]["wilayah"]] == ["Pulau Jawa"]


@pytest.mark.asyncio
async def test_admin_tv_video_accepts_youtube_url(client, clean_db):
    use_user(clean_db.admin)
    response = await client.put(
        "/api/admin/settings",
        json={"settings": {"tv_video_url": "https://youtu.be/AbCdEfGhI_1"}},
    )
    assert response.status_code == 200
    settings = {item["key"]: item["value"] for item in response.json()}
    assert settings["tv_video_url"] == "https://www.youtube.com/watch?v=AbCdEfGhI_1"

    prices = await client.get("/api/prices")
    assert prices.status_code == 200
    assert prices.json()["mata_uang"] == "IDR"
    assert "max-age=30" in prices.headers["Cache-Control"]
    assert "s-maxage=300" in prices.headers["Cache-Control"]


@pytest.mark.asyncio
async def test_prices_rate_limit_returns_429_not_500(client, monkeypatch):
    from app.services import rate_limit

    monkeypatch.setattr("app.api.routes.prices.get_gold_prices", sample_gold_prices)
    custom_policies = list(rate_limit._POLICIES)
    custom_policies[9] = rate_limit.RatePolicy("prices", 10, 60)
    monkeypatch.setattr(rate_limit, "_POLICIES", tuple(custom_policies))
    headers = {"X-Forwarded-For": "198.51.100.27"}

    for _ in range(10):
        response = await client.get("/api/prices?all_regions=true", headers=headers)
        assert response.status_code == 200

    limited = await client.get("/api/prices?all_regions=true", headers=headers)
    assert limited.status_code == 429
    assert limited.json()["detail"] == "Terlalu banyak permintaan. Silakan coba lagi nanti."
    assert limited.headers["Retry-After"]
    assert limited.headers["X-RateLimit-Limit"] == "10"


@pytest.mark.asyncio
async def test_reports_and_admin_authorization(client, clean_db):
    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    denied = await client.get("/api/reports/daily")
    assert denied.status_code == 403
    use_user(clean_db.admin)
    report = await client.get("/api/reports/daily")
    assert report.status_code == 200
    assert report.json()["totals"]["total"] == 1
    dashboard = await client.get("/api/admin/dashboard")
    assert dashboard.status_code == 200
    assert dashboard.json()["active_waiting"] == 1


@pytest.mark.asyncio
async def test_daily_close_only_cancels_waiting_and_skipped(client, clean_db):
    from app.services.queue_service import business_today
    from app.worker import process_day_close

    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    created = [
        (await client.post("/api/tickets/backup", json={"service_id": str(service_id)})).json()
        for _ in range(3)
    ]
    async with SessionLocal() as db:
        from app.models import Ticket

        for index, status in enumerate((TicketStatus.WAITING, TicketStatus.SKIPPED, TicketStatus.CALLED)):
            ticket = await db.get(Ticket, uuid.UUID(created[index]["id"]))
            ticket.status = status
        await db.commit()
    async with SessionLocal() as db:
        await process_day_close(db, {"date": business_today().isoformat()}, clean_db.branch.id)
    async with SessionLocal() as db:
        from app.models import Ticket

        statuses = [
            (await db.get(Ticket, uuid.UUID(item["id"]))).status.value
            for item in created
        ]
    assert statuses == ["cancelled", "cancelled", "called"]


@pytest.mark.asyncio
async def test_survey_and_invalid_settings(client, clean_db):
    from app.state_machine import utcnow

    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    created = await client.post("/api/tickets/backup", json={"service_id": str(service_id)})
    token = created.json()["token"]
    async with SessionLocal() as db:
        from app.models import Ticket

        ticket = await db.get(Ticket, uuid.UUID(created.json()["id"]))
        ticket.status = TicketStatus.COMPLETED
        ticket.completed_at = utcnow()
        await db.commit()
    survey = await client.post(f"/api/tickets/{token}/survey", json={"rating": 5, "comment": "Baik"})
    assert survey.status_code == 200
    assert survey.json()["satisfaction_rating"] == 5
    duplicate = await client.post(f"/api/tickets/{token}/survey", json={"rating": 4})
    assert duplicate.status_code == 409

    use_user(clean_db.admin)
    invalid = await client.put("/api/admin/settings", json={"settings": {"reminder_threshold": "bukan-angka"}})
    assert invalid.status_code == 422


@pytest.mark.asyncio
async def test_tracking_link_expires_on_finish_and_skip_with_reason(client, clean_db):
    from app.state_machine import utcnow

    use_user(clean_db.staff)
    service_id = clean_db.services["A"].id
    counter_id = clean_db.counter_a.id

    t1 = (await client.post("/api/tickets/backup", json={"service_id": str(service_id)})).json()
    t2 = (await client.post("/api/tickets/backup", json={"service_id": str(service_id)})).json()

    assert (await client.get(f"/api/tickets/{t1['token']}")).status_code == 200
    assert (await client.post(f"/api/counters/{counter_id}/call-next")).status_code == 200
    assert (await client.post(f"/api/tickets/{t1['id']}/start")).status_code == 200
    assert (await client.post(f"/api/tickets/{t1['id']}/finish", json={"transaction_outcome": "transacted"})).status_code == 200

    # Within the 5-minute grace window after completion, tracking remains accessible for the survey.
    assert (await client.get(f"/api/tickets/{t1['token']}")).status_code == 200

    async with SessionLocal() as db:
        from app.models import Ticket

        ticket = await db.get(Ticket, uuid.UUID(t1["id"]))
        ticket.completed_at = utcnow() - timedelta(minutes=6)
        await db.commit()

    finished_track = await client.get(f"/api/tickets/{t1['token']}")
    assert finished_track.status_code == 410
    assert "tidak aktif" in finished_track.json()["detail"].lower()

    assert (await client.post(f"/api/counters/{counter_id}/call-next")).status_code == 200
    skipped = await client.post(f"/api/tickets/{t2['id']}/skip", json={"reason": "Customer tidak ada di tempat"})
    assert skipped.status_code == 200
    assert skipped.json()["ticket"]["status"] == "skipped"

    skipped_track = await client.get(f"/api/tickets/{t2['token']}")
    assert skipped_track.status_code == 200
    assert skipped_track.json()["status"] == "skipped"

    async with SessionLocal() as db:
        from app.models import ActivityLog

        logs = (
            await db.execute(
                select(ActivityLog).where(
                    ActivityLog.entity_type == "ticket",
                    ActivityLog.entity_id == t2["id"],
                )
            )
        ).scalars().all()
        assert any(log.action == "ticket.skipped" and "Customer tidak ada di tempat" in log.summary for log in logs)
