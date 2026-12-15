import re
import secrets
import uuid
from datetime import date, datetime, timedelta
from zoneinfo import ZoneInfo

from fastapi import HTTPException, status
from sqlalchemy import func, select
from sqlalchemy import text as sql_text
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import selectinload

from ..config import get_settings
from ..models import (
    Branch,
    Counter,
    DeliveryStatus,
    MediaAsset,
    MessageDirection,
    Service,
    Ticket,
    TicketStatus,
    User,
    WaMessage,
)
from ..state_machine import ensure_aware, transition, utcnow
from .activity_service import record_ticket_activity
from .gold_price_service import get_gold_price_history, get_gold_prices
from .jobs import enqueue_job, enqueue_realtime_event
from .settings_service import get_settings_map, render_template


def business_now() -> datetime:
    return datetime.now(ZoneInfo(get_settings().business_timezone))


def business_today() -> date:
    return business_now().date()


TICKET_EXPIRE_MINUTES_AFTER_THIRD_CALL = 15
TICKET_END_GRACE_MINUTES = 5


def is_ticket_expired(ticket: Ticket, now: datetime | None = None) -> bool:
    if ticket.transaction_outcome == "expired":
        return True
    current_now = now or utcnow()
    if ticket.status in {TicketStatus.COMPLETED, TicketStatus.SKIPPED, TicketStatus.CANCELLED}:
        ended_at = ticket.completed_at or ticket.cancelled_at or ticket.called_at or ticket.started_at or ticket.created_at
        if ended_at is None:
            return True
        return ensure_aware(ended_at) + timedelta(minutes=TICKET_END_GRACE_MINUTES) <= current_now
    if ticket.status == TicketStatus.CALLED and ticket.call_count >= 3 and ticket.called_at is not None:
        return ensure_aware(ticket.called_at) + timedelta(minutes=TICKET_EXPIRE_MINUTES_AFTER_THIRD_CALL) <= current_now
    return False


async def expire_ticket_if_needed(db: AsyncSession, ticket: Ticket, now: datetime | None = None) -> bool:
    current_now = now or utcnow()
    if ticket.status == TicketStatus.CALLED and ticket.call_count >= 3 and ticket.called_at is not None:
        if ensure_aware(ticket.called_at) + timedelta(minutes=TICKET_EXPIRE_MINUTES_AFTER_THIRD_CALL) <= current_now:
            transition(ticket, TicketStatus.CANCELLED, at=current_now)
            ticket.transaction_outcome = "expired"
            await record_ticket_activity(
                db,
                ticket,
                actor=None,
                actor_name="Sistem",
                action="ticket.expired",
                summary=f"Tiket {ticket.ticket_code} kedaluwarsa (15 menit setelah panggilan ke-3)",
            )
            return True
    return False


async def get_active_service(db: AsyncSession, service_id: uuid.UUID, *, branch_id: uuid.UUID | None = None) -> Service:
    service = await db.get(Service, service_id)
    if not service or not service.active or (branch_id and service.branch_id != branch_id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak tersedia")
    return service


async def next_queue_number(db: AsyncSession, service_id: uuid.UUID, ticket_date: date) -> int:
    service = await db.get(Service, service_id)
    if not service:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak tersedia")
    if db.bind.dialect.name == "postgresql":
        lock_key = f"queue:{service.branch_id}:{ticket_date.isoformat()}:{service_id}"
        await db.execute(sql_text("SELECT pg_advisory_xact_lock(hashtext(:key))"), {"key": lock_key})
    result = await db.execute(
        select(func.max(Ticket.queue_number)).where(
            Ticket.branch_id == service.branch_id,
            Ticket.ticket_date == ticket_date,
            Ticket.service_id == service_id,
        )
    )
    return (result.scalar_one_or_none() or 0) + 1


async def create_ticket(
    db: AsyncSession,
    service_id: uuid.UUID,
    *,
    customer_name: str | None = None,
    phone: str | None = None,
    source: str = "whatsapp",
    branch_id: uuid.UUID | None = None,
    actor: User | None = None,
) -> Ticket:
    service = await get_active_service(db, service_id, branch_id=branch_id)
    ticket_date = business_today()
    number = await next_queue_number(db, service_id, ticket_date)
    queued_at = utcnow()
    if db.bind.dialect.name == "postgresql":
        queued_at = await db.scalar(sql_text("SELECT clock_timestamp()"))
    ticket = Ticket(
        branch_id=service.branch_id,
        ticket_date=ticket_date,
        service_id=service_id,
        queue_number=number,
        ticket_code=f"{service.code}-{number:03d}",
        customer_name=customer_name,
        phone=phone,
        token=secrets.token_urlsafe(24),
        status=TicketStatus.WAITING,
        queued_at=queued_at,
        message_wa=source,
    )
    db.add(ticket)
    await db.flush()
    await db.refresh(ticket, ["branch", "service"])
    await record_ticket_activity(
        db,
        ticket,
        actor=actor,
        actor_name=actor.name if actor else "Pelanggan",
        action="ticket.created",
        summary=f"Tiket {ticket.ticket_code} dibuat melalui {source}",
        metadata={"source": source, "queue_number": ticket.queue_number},
    )
    if get_settings().monitor_cs_enabled:
        try:
            from .monitor_cs import dispatch_ready_monitor_cs_counters

            async with db.begin_nested():
                await dispatch_ready_monitor_cs_counters(db, ticket.branch_id)
        except Exception:
            pass
    return ticket


async def get_ticket_by_token(db: AsyncSession, token: str, *, for_update: bool = False) -> Ticket:
    query = (
        select(Ticket)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter).selectinload(Counter.service))
        .where(Ticket.token == token)
    )
    if for_update:
        query = query.with_for_update()
    result = await db.execute(query)
    ticket = result.scalar_one_or_none()
    if not ticket:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Tiket tidak ditemukan")
    return ticket


async def queue_metrics(db: AsyncSession, ticket: Ticket) -> tuple[int, int, int]:
    waiting_result = await db.execute(
        select(func.count())
        .select_from(Ticket)
        .where(
            Ticket.branch_id == ticket.branch_id,
            Ticket.ticket_date == ticket.ticket_date,
            Ticket.service_id == ticket.service_id,
            Ticket.status == TicketStatus.WAITING,
        )
    )
    waiting_count = int(waiting_result.scalar_one())
    if ticket.status != TicketStatus.WAITING:
        return 0, 0, waiting_count
    ahead_result = await db.execute(
        select(func.count())
        .select_from(Ticket)
        .where(
            Ticket.branch_id == ticket.branch_id,
            Ticket.ticket_date == ticket.ticket_date,
            Ticket.service_id == ticket.service_id,
            Ticket.status == TicketStatus.WAITING,
            Ticket.queue_number < ticket.queue_number,
        )
    )
    ahead = int(ahead_result.scalar_one())
    return ahead + 1, (ahead + 1) * ticket.service.avg_duration_minutes, waiting_count


async def call_next_ticket_for_counter(
    db: AsyncSession,
    *,
    branch_id: uuid.UUID,
    counter: Counter,
    service_id: uuid.UUID | None = None,
    all_services: bool = False,
    actor: User | None = None,
) -> Ticket | None:
    """Call the next waiting ticket for a counter, enqueueing WA, reminders, and realtime updates."""
    from .settings_service import get_settings_map

    query = select(Ticket).where(Ticket.branch_id == branch_id, Ticket.status == TicketStatus.WAITING)
    if service_id:
        query = query.where(Ticket.service_id == service_id).order_by(
            Ticket.queue_number, Ticket.queued_at, Ticket.id
        )
    elif all_services or not counter.service_id:
        query = query.order_by(Ticket.queued_at, Ticket.id)
    else:
        query = query.where(Ticket.service_id == counter.service_id).order_by(
            Ticket.queue_number, Ticket.queued_at, Ticket.id
        )
    result = await db.execute(
        query.options(selectinload(Ticket.service), selectinload(Ticket.branch), selectinload(Ticket.counter))
        .with_for_update(skip_locked=True)
        .limit(1)
    )
    ticket = result.scalar_one_or_none()
    if not ticket:
        return None

    transition(ticket, TicketStatus.CALLED, counter_id=counter.id, user_id=actor.id if actor else None)
    await record_ticket_activity(
        db,
        ticket,
        actor=actor,
        actor_name=actor.name if actor else "Monitor-CS",
        action="ticket.called",
        summary=f"Tiket {ticket.ticket_code} dipanggil ke {counter.name}",
    )
    if ticket.phone:
        settings = await get_settings_map(db, branch_id=ticket.branch_id)
        text = render_template(
            settings["wa_templates"]["called"],
            {
                "nomor_antrian": ticket.ticket_code,
                "kode": ticket.ticket_code,
                "nama": ticket.customer_name or ticket.phone or ticket.ticket_code,
                "loket": counter.name,
            },
        )
        await enqueue_message(
            db,
            branch_id=ticket.branch_id,
            phone=ticket.phone,
            text=text,
            kind="called",
            ticket_id=ticket.id,
            unique_key=f"called:{ticket.id}:{ticket.call_count}",
        )
    await enqueue_waiting_reminders(db, branch_id=ticket.branch_id, service_id=ticket.service_id)
    await enqueue_ticket_realtime_updates(db, ticket)
    await enqueue_realtime_event(
        db,
        f"display.{ticket.branch.code}",
        "ticket.called",
        {"ticket_code": ticket.ticket_code, "counter_name": counter.name},
        branch_id=ticket.branch_id,
    )
    from .monitor_cs import push_call_to_monitor_cs
    await push_call_to_monitor_cs(db, ticket)
    return ticket


async def enqueue_waiting_reminders(
    db: AsyncSession,
    *,
    branch_id: uuid.UUID,
    service_id: uuid.UUID | None = None,
) -> None:
    """Immediately enqueue reminder jobs for waiting tickets within the branch reminder threshold."""
    from .jobs import enqueue_job
    from .settings_service import get_setting

    if not await get_setting(db, "reminder_enabled", True, branch_id=branch_id):
        return
    threshold = int(await get_setting(db, "reminder_threshold", 2, branch_id=branch_id))
    if threshold <= 0:
        return

    query = (
        select(Ticket)
        .options(selectinload(Ticket.service))
        .where(
            Ticket.branch_id == branch_id,
            Ticket.ticket_date == business_today(),
            Ticket.status == TicketStatus.WAITING,
            Ticket.phone.is_not(None),
        )
    )
    if service_id is not None:
        query = query.where(Ticket.service_id == service_id)
    waiting_tickets = (await db.execute(query.order_by(Ticket.queue_number.asc()))).scalars().all()
    for ticket in waiting_tickets:
        position, _, _ = await queue_metrics(db, ticket)
        if 1 <= position <= threshold:
            await enqueue_job(
                db,
                "ticket.remind",
                {"ticket_id": str(ticket.id)},
                branch_id=branch_id,
                unique_key=f"reminder-job:{ticket.ticket_date}:{ticket.id}",
                delay_seconds=0,
            )


async def get_display_payload(db: AsyncSession, branch: Branch) -> dict:
    called_result = await db.execute(
        select(Ticket)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter))
        .where(
            Ticket.branch_id == branch.id,
            Ticket.status.in_([TicketStatus.CALLED, TicketStatus.SERVING]),
            Ticket.called_at.is_not(None),
        )
        .order_by(Ticket.called_at.desc())
        .limit(12)
    )
    called = called_result.scalars().all()
    serving_result = await db.execute(
        select(Ticket)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter))
        .where(
            Ticket.branch_id == branch.id,
            Ticket.status == TicketStatus.SERVING,
            Ticket.started_at.is_not(None),
        )
        .order_by(Ticket.started_at.desc())
        .limit(12)
    )
    serving = serving_result.scalars().all()
    settings = await get_settings_map(db, branch_id=branch.id)
    gold_prices = (
        await get_gold_prices(
            karat_region=branch.gold_karat_region,
            buyback_region=branch.gold_buyback_region,
            db=db,
        )
        if settings["gold_prices_enabled"]
        else None
    )
    gold_price_history = (
        await get_gold_price_history(
            db,
            buyback_region=branch.gold_buyback_region,
            karat_region=branch.gold_karat_region,
            days=7,
        )
        if settings["gold_prices_enabled"]
        else []
    )
    services_result = await db.execute(
        select(Service).where(Service.branch_id == branch.id, Service.active).order_by(Service.sort_order, Service.code)
    )
    services = services_result.scalars().all()
    next_tickets: list[Ticket] = []
    for service in services:
        result = await db.execute(
            select(Ticket)
            .options(selectinload(Ticket.service))
            .where(
                Ticket.branch_id == branch.id,
                Ticket.service_id == service.id,
                Ticket.status == TicketStatus.WAITING,
            )
            .order_by(Ticket.queue_number, Ticket.queued_at)
            .limit(1)
        )
        next_ticket = result.scalar_one_or_none()
        if next_ticket:
            next_tickets.append(next_ticket)
    tv_video_url = str(settings["tv_video_url"] or "")
    media_match = re.fullmatch(r"/api/media/([a-f0-9]{32}\.(?:mp4|webm))", tv_video_url)
    if media_match:
        media_asset = await db.get(MediaAsset, media_match.group(1))
        if media_asset:
            playback_filename = media_asset.playback_filename or media_asset.filename
            tv_video_url = f"{tv_video_url}?v={playback_filename}"
    return {
        "branch": {"id": branch.id, "code": branch.code, "name": branch.name, "active": branch.active},
        "serving": [
            {
                "id": ticket.id,
                "ticket_code": ticket.ticket_code,
                "service_code": ticket.service.code,
                "service_name": ticket.service.name,
                "counter_name": ticket.counter.name if ticket.counter else None,
                "started_at": ticket.started_at,
            }
            for ticket in serving
        ],
        "called": [
            {
                "id": ticket.id,
                "ticket_code": ticket.ticket_code,
                "service_code": ticket.service.code,
                "service_name": ticket.service.name,
                "counter_name": ticket.counter.name if ticket.counter else None,
                "called_at": ticket.called_at,
                "call_count": ticket.call_count,
            }
            for ticket in called
        ],
        "next": [
            {
                "ticket_code": ticket.ticket_code,
                "service_code": ticket.service.code,
                "service_name": ticket.service.name,
                "queue_number": ticket.queue_number,
            }
            for ticket in next_tickets
        ],
        "tv_video": {
            "enabled": settings["tv_video_enabled"] is True,
            "url": tv_video_url,
            "title": str(settings["tv_video_title"] or ""),
        },
        "gold_prices": gold_prices,
        "gold_price_history": gold_price_history,
        "services": [
            {
                "id": service.id,
                "branch_id": service.branch_id,
                "code": service.code,
                "name": service.name,
                "avg_duration_minutes": service.avg_duration_minutes,
                "active": service.active,
                "sort_order": service.sort_order,
            }
            for service in services
        ],
        "server_time": utcnow(),
    }


async def update_service_average(db: AsyncSession, service_id: uuid.UUID) -> None:
    result = await db.execute(
        select(Ticket.started_at, Ticket.completed_at)
        .where(
            Ticket.service_id == service_id,
            Ticket.status == TicketStatus.COMPLETED,
            Ticket.started_at.is_not(None),
            Ticket.completed_at.is_not(None),
        )
        .order_by(Ticket.completed_at.desc())
        .limit(50)
    )
    durations = [
        (completed - started).total_seconds() / 60
        for started, completed in result.all()
        if completed and started and completed >= started
    ]
    if not durations:
        return
    service = await db.get(Service, service_id)
    if service:
        service.avg_duration_minutes = max(1, round(sum(durations) / len(durations)))


def public_ticket_url(token: str) -> str:
    return f"{get_settings().effective_tracking_base_url}/t/{token}"


async def enqueue_message(
    db: AsyncSession,
    *,
    branch_id: uuid.UUID,
    phone: str,
    text: str,
    kind: str,
    ticket_id: uuid.UUID | None = None,
    unique_key: str | None = None,
    buttons: list[dict[str, str]] | None = None,
) -> WaMessage:
    if unique_key:
        if db.bind.dialect.name == "postgresql":
            await db.execute(
                sql_text("SELECT pg_advisory_xact_lock(hashtext(:key))"),
                {"key": f"wa-message:{branch_id}:{unique_key}"},
            )
        result = await db.execute(select(WaMessage).where(WaMessage.branch_id == branch_id, WaMessage.dedupe_key == unique_key))
        existing = result.scalar_one_or_none()
        if existing:
            return existing
    message = WaMessage(
        branch_id=branch_id,
        ticket_id=ticket_id,
        direction=MessageDirection.OUTBOUND,
        kind=kind,
        delivery_status=DeliveryStatus.PENDING,
        dedupe_key=unique_key,
        payload={"text": text, "buttons": buttons} if buttons else {"text": text},
    )
    try:
        async with db.begin_nested():
            db.add(message)
            await db.flush()
    except IntegrityError:
        if not unique_key:
            raise
        result = await db.execute(select(WaMessage).where(WaMessage.branch_id == branch_id, WaMessage.dedupe_key == unique_key))
        existing = result.scalar_one_or_none()
        if existing:
            return existing
        raise
    await enqueue_job(
        db,
        "wa.send",
        {"message_id": str(message.id), "phone": phone, "text": text, "buttons": buttons},
        branch_id=branch_id,
        unique_key=unique_key,
    )
    return message


async def enqueue_ticket_realtime_updates(db: AsyncSession, ticket: Ticket) -> None:
    """Emit realtime updates for counter, queue, ticket tracking, and display channels."""
    counter_name = ticket.counter.name if ticket.counter else None
    await enqueue_realtime_event(
        db,
        f"counter.{ticket.counter_id}",
        "counter.updated",
        {"ticket_id": str(ticket.id), "ticket_code": ticket.ticket_code, "status": ticket.status.value},
        branch_id=ticket.branch_id,
    )
    await enqueue_realtime_event(
        db,
        f"queue.{ticket.branch.code}.{ticket.service.code}",
        "queue.updated",
        {"ticket_code": ticket.ticket_code, "status": ticket.status.value, "counter_name": counter_name},
        branch_id=ticket.branch_id,
    )
    await enqueue_realtime_event(
        db,
        f"ticket.{ticket.token}",
        "ticket.status",
        {"status": ticket.status.value, "ticket_code": ticket.ticket_code, "counter_name": counter_name},
        branch_id=ticket.branch_id,
    )
    await enqueue_realtime_event(
        db,
        f"display.{ticket.branch.code}",
        "display.updated",
        {"ticket_code": ticket.ticket_code, "status": ticket.status.value, "counter_name": counter_name},
        branch_id=ticket.branch_id,
    )


async def complete_ticket(
    db: AsyncSession,
    ticket: Ticket,
    *,
    outcome: str = "transacted",
    actor: User | None = None,
    summary: str | None = None,
    metadata: dict | None = None,
) -> None:
    """Transition an active ticket (CALLED/SERVING) to COMPLETED and notify channels."""
    if ticket.status == TicketStatus.CALLED:
        transition(ticket, TicketStatus.SERVING)
    transition(ticket, TicketStatus.COMPLETED)
    ticket.transaction_outcome = outcome
    await record_ticket_activity(
        db,
        ticket,
        actor=actor,
        action="ticket.completed",
        summary=summary
        or f"Pelayanan tiket {ticket.ticket_code} selesai ({'Jadi transaksi' if outcome == 'transacted' else 'Tidak transaksi'})",
        metadata=metadata or {"transaction_outcome": outcome},
    )
    await update_service_average(db, ticket.service_id)
    await enqueue_ticket_realtime_updates(db, ticket)
