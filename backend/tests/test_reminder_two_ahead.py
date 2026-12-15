import pytest
from conftest import use_user
from sqlalchemy import select

from app.database import SessionLocal
from app.models import Job, Ticket, TicketStatus, WaMessage
from app.services.queue_service import business_today, create_ticket
from app.worker import _reminder_candidates, process_ticket_reminder


@pytest.mark.asyncio
async def test_reminder_candidates_batch_positions_per_service(clean_db) -> None:
    today = business_today()
    first_without_phone = Ticket(
        branch_id=clean_db.branch.id,
        ticket_date=today,
        service_id=clean_db.services["A"].id,
        queue_number=1,
        ticket_code="A-001",
        token="token-a-1",
        status=TicketStatus.WAITING,
    )
    second_with_phone = Ticket(
        branch_id=clean_db.branch.id,
        ticket_date=today,
        service_id=clean_db.services["A"].id,
        queue_number=2,
        ticket_code="A-002",
        token="token-a-2",
        phone="628111000002",
        status=TicketStatus.WAITING,
    )
    third_with_phone = Ticket(
        branch_id=clean_db.branch.id,
        ticket_date=today,
        service_id=clean_db.services["A"].id,
        queue_number=3,
        ticket_code="A-003",
        token="token-a-3",
        phone="628111000003",
        status=TicketStatus.WAITING,
    )
    other_service = Ticket(
        branch_id=clean_db.branch.id,
        ticket_date=today,
        service_id=clean_db.services["B"].id,
        queue_number=1,
        ticket_code="B-001",
        token="token-b-1",
        phone="628111000004",
        status=TicketStatus.WAITING,
    )

    async with SessionLocal() as db:
        db.add_all([first_without_phone, second_with_phone, third_with_phone, other_service])
        await db.commit()
        candidates = await _reminder_candidates(db, clean_db.branch.id, today, threshold=2)

    assert set(candidates) == {second_with_phone.id, other_service.id}


@pytest.mark.asyncio
async def test_reminder_enqueued_immediately_at_two_queues_remaining(client, clean_db) -> None:
    async with SessionLocal() as db:
        t1 = await create_ticket(
            db,
            clean_db.services["A"].id,
            branch_id=clean_db.branch.id,
            customer_name="Satu",
            phone="628111000001",
            source="kiosk",
        )
        t2 = await create_ticket(
            db,
            clean_db.services["A"].id,
            branch_id=clean_db.branch.id,
            customer_name="Dua",
            phone="628111000002",
            source="kiosk",
        )
        t3 = await create_ticket(
            db,
            clean_db.services["A"].id,
            branch_id=clean_db.branch.id,
            customer_name="Tiga",
            phone="628111000003",
            source="kiosk",
        )
        t4 = await create_ticket(
            db,
            clean_db.services["A"].id,
            branch_id=clean_db.branch.id,
            customer_name="Empat",
            phone="628111000004",
            source="kiosk",
        )
        await db.commit()
        t2_id, t3_id, t4_id = t2.id, t3.id, t4.id

    use_user(clean_db.staff)
    counter_id = clean_db.counters["A"].id

    # Calling T1 puts T2 at pos=1, T3 at pos=2, T4 at pos=3.
    res1 = await client.post(f"/api/counters/{counter_id}/call-next")
    assert res1.status_code == 200

    async with SessionLocal() as db:
        jobs = (
            await db.scalars(
                select(Job).where(Job.job_type == "ticket.remind")
            )
        ).all()
        reminded_ids = {job.payload["ticket_id"] for job in jobs}
        assert str(t2_id) in reminded_ids
        assert str(t3_id) in reminded_ids
        assert str(t4_id) not in reminded_ids

        # Execute reminder job for T3 (2 queues remaining)
        await process_ticket_reminder(db, {"ticket_id": str(t3_id)}, clean_db.branch.id)
        msgs = (
            await db.scalars(
                select(WaMessage).where(
                    WaMessage.ticket_id == t3_id,
                    WaMessage.kind == "reminder",
                )
            )
        ).all()
        assert len(msgs) == 1

    # Finish T1, then call T2 -> T4 moves to pos=2 and gets reminder immediately
    await client.post(f"/api/tickets/{res1.json()['ticket']['id']}/cancel-service", json={"reason": "Test"})
    res2 = await client.post(f"/api/counters/{counter_id}/call-next")
    assert res2.status_code == 200

    async with SessionLocal() as db:
        jobs = (
            await db.scalars(
                select(Job).where(Job.job_type == "ticket.remind")
            )
        ).all()
        reminded_ids = {job.payload["ticket_id"] for job in jobs}
        assert str(t4_id) in reminded_ids
