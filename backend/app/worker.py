import asyncio
import logging
import signal
import socket
import uuid
from datetime import date, time, timedelta
from typing import Any

import httpx
import redis.asyncio as redis
from redis.exceptions import RedisError, ResponseError
from sqlalchemy import and_, func, or_, select, text
from sqlalchemy.ext.asyncio import AsyncConnection, AsyncEngine, AsyncSession
from sqlalchemy.orm import selectinload

from .config import get_settings
from .database import SessionLocal, engine
from .models import (
    Branch,
    DeliveryStatus,
    Job,
    JobStatus,
    Ticket,
    TicketStatus,
    WaMessage,
)
from .services.activity_service import record_ticket_activity
from .services.branch_service import get_branch_by_id
from .services.gold_price_service import get_gold_prices
from .services.jobs import (
    JOB_GROUP,
    JOB_STREAM,
    acknowledge_stream_messages,
    claim_next_job,
    claim_stream_job,
    complete_job,
    dispatch_pending_jobs,
    enqueue_branch_counter_updates,
    enqueue_job,
    enqueue_realtime_event,
    fail_job,
)
from .services.monitor_cs import poll_monitor_cs_events, sync_monitor_cs_counters
from .services.queue_service import (
    business_now,
    business_today,
    enqueue_message,
    enqueue_ticket_realtime_updates,
    expire_ticket_if_needed,
    public_ticket_url,
    queue_metrics,
)
from .services.realtime import hub
from .services.settings_service import (
    ensure_defaults,
    get_setting,
    get_settings_map,
    load_settings_by_branch,
    render_template,
)
from .services.shortener import shorten_url
from .services.staff_directory import (
    DEFAULT_STAFF_SHEET_URL,
    ensure_staff_directory_synced,
    sync_all_active_branches_staff,
)
from .services.whatsapp import DialClient, WaGatewayError
from .state_machine import utcnow

logger = logging.getLogger("antrian.worker")
_stop = asyncio.Event()

_LEADER_LOCK_ID = 727272101
_LEADER_RETRY_SECONDS = 5.0
_LEADER_KEEPALIVE_SECONDS = 10.0
_RECOVER_STUCK_INTERVAL_SECONDS = 30.0
_XAUTOCLAIM_INTERVAL_SECONDS = 10.0
_DISPATCH_INTERVAL_SECONDS = 30.0
_POSTGRES_FALLBACK_INTERVAL_SECONDS = 30.0
_STREAM_BLOCK_IDLE_MS = 5000
_STREAM_BLOCK_LEADER_POLL_MS = 2500


class WorkerLeaderLock:
    """Session-level PostgreSQL advisory lock for gating periodic sync tasks to a single worker pod."""

    def __init__(self, db_engine: AsyncEngine, lock_id: int = _LEADER_LOCK_ID) -> None:
        self._engine = db_engine
        self._lock_id = lock_id
        self._conn: AsyncConnection | None = None
        self._is_leader = False
        self._last_attempt = -_LEADER_RETRY_SECONDS
        self._last_keepalive = 0.0

    @property
    def is_leader(self) -> bool:
        return self._is_leader

    async def _close_conn(self) -> None:
        if self._conn is not None:
            try:
                await self._conn.close()
            except Exception:
                pass
            self._conn = None

    async def ensure(self, now: float) -> bool:
        if self._engine.dialect.name == "sqlite":
            self._is_leader = True
            return True

        if self._is_leader and self._conn is not None:
            if now - self._last_keepalive < _LEADER_KEEPALIVE_SECONDS:
                return True
            try:
                await self._conn.execute(text("SELECT 1"))
                self._last_keepalive = now
                return True
            except Exception as exc:
                logger.warning("Koneksi leader advisory lock terputus, melepas kepemimpinan: %s", exc)
                self._is_leader = False
                await self._close_conn()
                self._last_attempt = now
                return False

        if now - self._last_attempt < _LEADER_RETRY_SECONDS:
            return False
        self._last_attempt = now

        conn: AsyncConnection | None = None
        try:
            conn = await self._engine.connect()
            conn = await conn.execution_options(isolation_level="AUTOCOMMIT")
            acquired = bool(
                (await conn.execute(text("SELECT pg_try_advisory_lock(:lock_id)"), {"lock_id": self._lock_id})).scalar()
            )
            if acquired:
                self._conn = conn
                self._is_leader = True
                self._last_keepalive = now
                logger.info("Worker mengambil alih kepemimpinan sync berkala (advisory lock %s)", self._lock_id)
                return True
            await conn.close()
            return False
        except Exception as exc:
            logger.warning("Gagal mencoba advisory lock leader worker: %s", exc)
            if conn is not None:
                try:
                    await conn.close()
                except Exception:
                    pass
            return False

    async def release(self) -> None:
        was_leader = self._is_leader
        self._is_leader = False
        if self._conn is not None:
            try:
                if was_leader and self._engine.dialect.name != "sqlite":
                    await self._conn.execute(text("SELECT pg_advisory_unlock(:lock_id)"), {"lock_id": self._lock_id})
            except Exception:
                pass
            await self._close_conn()


def request_stop(*_args) -> None:
    _stop.set()


async def handle_status(db, data: dict[str, Any], branch_id: uuid.UUID) -> None:
    provider_id = data.get("provider_message_id")
    status_value = str(data.get("status", "")).lower()
    if not provider_id:
        return
    mapping = {
        "sent": DeliveryStatus.SENT,
        "accepted": DeliveryStatus.SENT,
        "delivered": DeliveryStatus.DELIVERED,
        "read": DeliveryStatus.READ,
        "failed": DeliveryStatus.FAILED,
        "error": DeliveryStatus.FAILED,
    }
    rank = {
        DeliveryStatus.PENDING: 0,
        DeliveryStatus.QUEUED: 1,
        DeliveryStatus.SENT: 2,
        DeliveryStatus.DELIVERED: 3,
        DeliveryStatus.READ: 4,
        DeliveryStatus.FAILED: 5,
    }
    delivery_status = mapping.get(status_value)
    if not delivery_status:
        return
    result = await db.execute(
        select(WaMessage)
        .where(WaMessage.branch_id == branch_id, WaMessage.provider_message_id == provider_id)
        .with_for_update()
    )
    message = result.scalar_one_or_none()
    if message and rank[delivery_status] >= rank[message.delivery_status]:
        message.delivery_status = delivery_status
        if delivery_status == DeliveryStatus.FAILED:
            message.error = str(data.get("error") or "Pengiriman gagal")[:1000]
        elif delivery_status != DeliveryStatus.SENT:
            message.error = None
        await db.commit()


_DIAL_DEFAULT_TEMPLATES = {
    "ticket": "tiketditerbitkan",
    "called": "nomordipanggil",
    "completed": "re_minta_ulasan",
    "reminder": "pengingatantrian",
}


async def _resolve_dial_template_name(db, branch_id: uuid.UUID, kind: str) -> str:
    meta_templates = await get_setting(db, "wa_meta_templates", {}, branch_id=branch_id)
    custom_template = (
        str(meta_templates.get(kind) or "").strip() if isinstance(meta_templates, dict) else ""
    )
    return custom_template or _DIAL_DEFAULT_TEMPLATES.get(kind, "")


async def process_wa_send(db, payload: dict[str, Any], branch_id: uuid.UUID) -> None:
    result = await db.execute(
        select(WaMessage)
        .where(WaMessage.id == uuid.UUID(payload["message_id"]), WaMessage.branch_id == branch_id)
        .with_for_update()
    )
    message = result.scalar_one_or_none()
    if not message or message.delivery_status in {DeliveryStatus.SENT, DeliveryStatus.DELIVERED, DeliveryStatus.READ}:
        return
    branch = await get_branch_by_id(db, branch_id)
    if not branch.active:
        raise WaGatewayError("Cabang nonaktif", retryable=False)

    settings = get_settings()
    use_tiket_workers = settings.tiket_workers_enabled and not settings.dial_api_enabled
    if not use_tiket_workers and not settings.dial_api_enabled:
        raise WaGatewayError("Dial.id WhatsApp API belum diaktifkan (DIAL_API_ENABLED=false)", retryable=False)

    template_name = await _resolve_dial_template_name(db, branch_id, message.kind)
    if not template_name:
        raise WaGatewayError(f"Template Dial.id untuk jenis '{message.kind}' belum dikonfigurasi", retryable=False)

    body_params: dict[str, str] = {}
    if message.ticket_id:
        ticket = await db.scalar(
            select(Ticket)
            .options(selectinload(Ticket.service), selectinload(Ticket.counter))
            .where(Ticket.id == message.ticket_id)
        )
        if ticket:
            customer_label = ticket.customer_name or "Customer"
            if message.kind == "ticket":
                tracking_url = await shorten_url(public_ticket_url(ticket.token))
                body_params = {
                    "{{1}}": ticket.ticket_code,
                    "{{2}}": customer_label,
                    "{{3}}": ticket.phone or str(payload.get("phone") or "-"),
                    "{{4}}": ticket.service.name if ticket.service else "-",
                    "{{5}}": tracking_url,
                }
            elif message.kind == "called":
                body_params = {
                    "{{1}}": ticket.ticket_code,
                    "{{2}}": ticket.counter.name if ticket.counter else "Counter",
                }
            elif message.kind == "completed":
                rating_url = await shorten_url(f"{settings.effective_tracking_base_url}/r/{ticket.token}")
                body_params = {
                    "{{1}}": ticket.ticket_code,
                    "{{2}}": rating_url,
                }
            elif message.kind == "reminder":
                rem_pos, _, _ = await queue_metrics(db, ticket)
                tracking_url = await shorten_url(public_ticket_url(ticket.token))
                body_params = {
                    "{{1}}": ticket.ticket_code,
                    "{{2}}": customer_label,
                    "{{3}}": str(rem_pos),
                    "{{4}}": tracking_url,
                }

    if use_tiket_workers:
        api_url = settings.tiket_workers_api_url.rstrip("/")
        if not api_url:
            raise WaGatewayError("TIKET_WORKERS_API_URL belum diisi", retryable=False)
        tw_key = settings.tiket_workers_api_key.get_secret_value().strip()
        tw_headers = {"X-API-Key": tw_key} if tw_key else {}
        try:
            async with httpx.AsyncClient(timeout=10.0) as client:
                resp = await client.post(
                    f"{api_url}/api/wa/send",
                    headers=tw_headers,
                    json={
                        "no_wa": payload["phone"],
                        "message": payload["text"],
                        "template_name": template_name,
                        "body_params": body_params,
                        "ref_id": message.id.hex,
                    },
                )
                resp.raise_for_status()
                resp_data = resp.json()
        except httpx.TimeoutException as exc:
            raise WaGatewayError("Timeout menghubungi tiket-workers API", retryable=True) from exc
        except httpx.HTTPError as exc:
            raise WaGatewayError(f"Gagal menghubungi tiket-workers API: {exc}", retryable=True) from exc
        message.delivery_status = DeliveryStatus.SENT
        message.provider_message_id = str(resp_data.get("task_id") or "") or None
        message.sent_at = utcnow()
        message.error = None
        await db.commit()
        return

    client = DialClient()
    provider_id = await client.send_template(
        payload["phone"],
        template_name,
        body_params,
        ref_id=message.id.hex,
    )
    message.delivery_status = DeliveryStatus.SENT
    message.provider_message_id = provider_id
    message.sent_at = utcnow()
    message.error = None
    await db.commit()


async def process_ticket_reminder(db, payload: dict[str, Any], branch_id: uuid.UUID) -> None:
    ticket = await db.scalar(
        select(Ticket).where(Ticket.id == uuid.UUID(payload["ticket_id"]), Ticket.branch_id == branch_id)
    )
    if not ticket or ticket.status != TicketStatus.WAITING or not ticket.phone:
        return
    if get_settings().dial_api_enabled and not await _resolve_dial_template_name(db, branch_id, "reminder"):
        return
    position, _, _ = await queue_metrics(db, ticket)
    if position > int(await get_setting(db, "reminder_threshold", 2, branch_id=branch_id)):
        return
    settings = await get_settings_map(db, branch_id=branch_id)
    text = render_template(
        settings["wa_templates"]["reminder"],
        {"nama": ticket.customer_name or "Customer", "posisi": position, "kode": ticket.ticket_code},
    )
    await enqueue_message(
        db,
        branch_id=branch_id,
        phone=ticket.phone,
        text=text,
        kind="reminder",
        ticket_id=ticket.id,
        unique_key=f"reminder:{ticket.ticket_date}:{ticket.id}",
    )
    await db.commit()


async def process_survey(db, payload: dict[str, Any], branch_id: uuid.UUID) -> None:
    ticket = await db.scalar(
        select(Ticket).where(Ticket.id == uuid.UUID(payload["ticket_id"]), Ticket.branch_id == branch_id)
    )
    if not ticket or not ticket.phone or ticket.satisfaction_rating is not None:
        return
    if get_settings().dial_api_enabled and not await _resolve_dial_template_name(db, branch_id, "survey"):
        return
    result = await db.execute(
        select(WaMessage.id)
        .where(
            WaMessage.branch_id == branch_id,
            WaMessage.ticket_id == ticket.id,
            WaMessage.kind == "survey",
        )
        .limit(1)
    )
    if result.scalar_one_or_none():
        return
    settings = await get_settings_map(db, branch_id=branch_id)
    text = render_template(
        settings["wa_templates"]["survey"],
        {"kode": ticket.ticket_code, "link": public_ticket_url(ticket.token)},
    )
    await enqueue_message(
        db,
        branch_id=branch_id,
        phone=ticket.phone,
        text=text,
        kind="survey",
        ticket_id=ticket.id,
        unique_key=f"survey:{ticket.id}",
    )
    await db.commit()


async def process_day_close(db, payload: dict[str, Any], branch_id: uuid.UUID) -> None:
    branch = await get_branch_by_id(db, branch_id)
    target_date = date.fromisoformat(payload["date"])
    result = await db.execute(
        select(Ticket)
        .where(
            Ticket.branch_id == branch.id,
            Ticket.ticket_date == target_date,
            Ticket.status.in_([TicketStatus.WAITING, TicketStatus.SKIPPED]),
        )
        .options(selectinload(Ticket.service), selectinload(Ticket.counter))
        .with_for_update(skip_locked=True)
    )
    tickets = result.scalars().all()
    now = utcnow()
    for ticket in tickets:
        ticket.status = TicketStatus.CANCELLED
        ticket.cancelled_at = now
        await record_ticket_activity(
            db,
            ticket,
            actor=None,
            actor_name="Sistem",
            action="ticket.cancelled",
            summary=f"Tiket {ticket.ticket_code} dibatalkan otomatis saat tutup cabang",
            metadata={"reason": "day_close", "ticket_date": target_date.isoformat()},
        )
        await enqueue_realtime_event(
            db,
            f"ticket.{ticket.token}",
            "ticket.status",
            {"status": TicketStatus.CANCELLED.value},
            branch_id=branch.id,
        )
    if tickets:
        await enqueue_realtime_event(
            db,
            f"display.{branch.code}",
            "display.updated",
            {"cancelled_count": len(tickets), "date": target_date.isoformat()},
            branch_id=branch.id,
        )
        await enqueue_branch_counter_updates(
            db,
            branch.id,
            {"cancelled_count": len(tickets), "date": target_date.isoformat()},
        )
    await db.commit()


async def process_job(db, job: Job) -> None:
    if job.job_type == "realtime.publish":
        await hub.publish(job.payload["channel"], job.payload["event"], job.payload["data"])
    elif job.job_type == "wa.send":
        await process_wa_send(db, job.payload, job.branch_id)
    elif job.job_type == "wa.status":
        await handle_status(db, job.payload, job.branch_id)
    elif job.job_type == "ticket.remind":
        await process_ticket_reminder(db, job.payload, job.branch_id)
    elif job.job_type == "ticket.survey":
        await process_survey(db, job.payload, job.branch_id)
    elif job.job_type == "day.close":
        await process_day_close(db, job.payload, job.branch_id)
    else:
        raise ValueError(f"Jenis job tidak dikenal: {job.job_type}")


async def recover_stuck_jobs() -> None:
    async with SessionLocal() as db:
        now = utcnow()
        result = await db.execute(
            select(Job).where(
                or_(
                    and_(Job.status == JobStatus.PROCESSING, Job.started_at < now - timedelta(minutes=10)),
                    and_(Job.status == JobStatus.QUEUED, Job.started_at < now - timedelta(minutes=2)),
                )
            )
            .with_for_update(skip_locked=True)
        )
        for job in result.scalars():
            job.status = JobStatus.PENDING
            job.started_at = None
            job.available_at = now
        await db.commit()


async def ensure_stream_group(client: redis.Redis) -> None:
    try:
        await client.xgroup_create(JOB_STREAM, JOB_GROUP, id="0-0", mkstream=True)
    except ResponseError as exc:
        if "BUSYGROUP" not in str(exc):
            raise


async def process_claimed_job(db: AsyncSession, job: Job) -> None:
    job_id = job.id
    job_type = job.job_type
    try:
        await process_job(db, job)
        await complete_job(db, job)
    except Exception as exc:
        logger.error("Job %s (%s) gagal: %s", job_id, job_type, type(exc).__name__)
        await db.rollback()
        async with SessionLocal() as failure_db:
            failed_job = await failure_db.get(Job, job_id)
            if failed_job:
                non_retryable = isinstance(exc, WaGatewayError) and not exc.retryable
                if non_retryable:
                    failed_job.max_attempts = failed_job.attempts
                if non_retryable or failed_job.attempts >= failed_job.max_attempts:
                    message_id = failed_job.payload.get("message_id")
                    if message_id:
                        message = await failure_db.get(WaMessage, uuid.UUID(message_id))
                        if message and message.delivery_status in {DeliveryStatus.PENDING, DeliveryStatus.QUEUED}:
                            message.delivery_status = DeliveryStatus.FAILED
                            message.error = str(exc)[:1000]
                await fail_job(failure_db, failed_job, f"{type(exc).__name__}: {exc}")


async def process_stream_messages(
    client: redis.Redis,
    consumer: str,
    *,
    run_autoclaim: bool = True,
    block_ms: int = _STREAM_BLOCK_IDLE_MS,
) -> int:
    messages: list[Any] = []
    if run_autoclaim:
        claimed = await client.xautoclaim(JOB_STREAM, JOB_GROUP, consumer, min_idle_time=60_000, start_id="0-0", count=10)
        messages = list(claimed[1])
    if not messages:
        response = await client.xreadgroup(JOB_GROUP, consumer, {JOB_STREAM: ">"}, count=10, block=block_ms)
        messages = [message for _, entries in response for message in entries]
    acknowledged: list[str] = []
    for stream_id, fields in messages:
        job_id = fields.get("job_id")
        if job_id:
            async with SessionLocal() as db:
                job = await claim_stream_job(db, job_id)
                if job:
                    await process_claimed_job(db, job)
        acknowledged.append(stream_id)
    await acknowledge_stream_messages(client, acknowledged)
    return len(messages)


async def process_postgres_fallback() -> bool:
    async with SessionLocal() as db:
        job = await claim_next_job(db)
        if not job:
            return False
        await process_claimed_job(db, job)
        return True


async def scheduler_tick() -> None:
    started_at = asyncio.get_running_loop().time()
    async with SessionLocal() as db:
        await get_gold_prices(db=db)
        branches = (await db.execute(select(Branch).where(Branch.active).order_by(Branch.code))).scalars().all()
        if not branches:
            return
        branch_ids = [branch.id for branch in branches]
        settings_by_branch = await load_settings_by_branch(db, branch_ids)
        today = business_today()
        now = business_now()
        current_utc = utcnow()

        # 1. Global query: all expired CALLED tickets across active branches
        called_expired = await db.execute(
            select(Ticket)
            .options(selectinload(Ticket.service), selectinload(Ticket.branch), selectinload(Ticket.counter))
            .where(
                Ticket.branch_id.in_(branch_ids),
                Ticket.status == TicketStatus.CALLED,
                Ticket.call_count >= 3,
                Ticket.called_at.is_not(None),
                Ticket.called_at <= current_utc - timedelta(minutes=15),
            )
        )
        for exp_ticket in called_expired.scalars():
            if await expire_ticket_if_needed(db, exp_ticket):
                await enqueue_ticket_realtime_updates(db, exp_ticket)

        # 2. Global query: prior-day WAITING/SKIPPED ticket dates per branch
        prior_days = await db.execute(
            select(Ticket.branch_id, Ticket.ticket_date)
            .where(
                Ticket.branch_id.in_(branch_ids),
                Ticket.status.in_([TicketStatus.WAITING, TicketStatus.SKIPPED]),
                Ticket.ticket_date < today,
            )
            .distinct()
        )
        for prior_branch_id, ticket_date in prior_days.all():
            await enqueue_job(
                db,
                "day.close",
                {"date": ticket_date.isoformat()},
                branch_id=prior_branch_id,
                unique_key=f"close:{ticket_date}",
            )

        # 3. Enqueue end-of-day close for branches past closing_time + collect reminder-enabled branches
        reminder_thresholds: dict[uuid.UUID, int] = {}
        for branch in branches:
            settings = settings_by_branch[branch.id]
            closing_time = time.fromisoformat(settings["closing_time"])
            if now.time() >= closing_time:
                await enqueue_job(
                    db,
                    "day.close",
                    {"date": today.isoformat()},
                    branch_id=branch.id,
                    unique_key=f"close:{today}",
                )
            if settings.get("reminder_enabled", True):
                reminder_thresholds[branch.id] = int(settings.get("reminder_threshold", 2))

        # 4. Global query: reminder candidates across all reminder-enabled branches
        if reminder_thresholds:
            reminder_candidates = await _reminder_candidates_global(db, list(reminder_thresholds), today)
            for cand_branch_id, ticket_id, rank_pos in reminder_candidates:
                if rank_pos <= reminder_thresholds.get(cand_branch_id, 2):
                    await enqueue_job(
                        db,
                        "ticket.remind",
                        {"ticket_id": str(ticket_id)},
                        branch_id=cand_branch_id,
                        unique_key=f"reminder-job:{today}:{ticket_id}",
                        delay_seconds=0,
                    )

        # 5. Global query: completed tickets needing satisfaction survey
        survey_tickets = await db.execute(
            select(Ticket.id, Ticket.branch_id).where(
                Ticket.branch_id.in_(branch_ids),
                Ticket.status == TicketStatus.COMPLETED,
                Ticket.phone.is_not(None),
                Ticket.satisfaction_rating.is_(None),
                Ticket.completed_at <= current_utc - timedelta(minutes=10),
                Ticket.completed_at >= current_utc - timedelta(days=1),
            )
        )
        for ticket_id, survey_branch_id in survey_tickets.all():
            await enqueue_job(
                db,
                "ticket.survey",
                {"ticket_id": str(ticket_id)},
                branch_id=survey_branch_id,
                unique_key=f"survey-job:{ticket_id}",
                delay_seconds=2,
            )

        await db.commit()
    elapsed_ms = (asyncio.get_running_loop().time() - started_at) * 1000
    if elapsed_ms >= 500:
        logger.warning("scheduler_tick lambat: %.1f ms untuk %d cabang", elapsed_ms, len(branches))


async def _reminder_candidates_global(
    db: AsyncSession,
    branch_ids: list[uuid.UUID],
    ticket_date: date,
) -> list[tuple[uuid.UUID, uuid.UUID, int]]:
    queue_positions = (
        select(
            Ticket.branch_id.label("branch_id"),
            Ticket.id.label("ticket_id"),
            Ticket.phone.label("phone"),
            func.rank()
            .over(
                partition_by=(Ticket.branch_id, Ticket.ticket_date, Ticket.service_id),
                order_by=Ticket.queue_number,
            )
            .label("queue_position"),
        )
        .where(
            Ticket.branch_id.in_(branch_ids),
            Ticket.ticket_date == ticket_date,
            Ticket.status == TicketStatus.WAITING,
        )
        .subquery()
    )
    rows = await db.execute(
        select(queue_positions.c.branch_id, queue_positions.c.ticket_id, queue_positions.c.queue_position).where(
            queue_positions.c.phone.is_not(None),
        )
    )
    return [(row[0], row[1], int(row[2])) for row in rows.all()]


async def _reminder_candidates(
    db: AsyncSession,
    branch_id: uuid.UUID,
    ticket_date: date,
    threshold: int,
) -> list[uuid.UUID]:
    return [
        ticket_id
        for _, ticket_id, pos in await _reminder_candidates_global(db, [branch_id], ticket_date)
        if pos <= threshold
    ]


async def run() -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")
    await hub.startup()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        try:
            loop.add_signal_handler(sig, request_stop)
        except NotImplementedError:
            pass
    async with SessionLocal() as db:
        await ensure_defaults(db)
        await db.commit()
    last_scheduler = 0.0
    last_staff_sync = 0.0
    last_monitor_cs_poll = 0.0
    last_monitor_cs_counters_sync = 0.0
    last_lm_rei_sync = 0.0
    last_recover_stuck = 0.0
    last_autoclaim = 0.0
    last_dispatch = 0.0
    last_pg_fallback = 0.0
    settings = get_settings()
    consumer = f"{socket.gethostname()}:{uuid.uuid4().hex[:12]}"
    leader = WorkerLeaderLock(engine)
    try:
        while not _stop.is_set():
            current = asyncio.get_running_loop().time()
            is_leader = await leader.ensure(current)

            if current - last_recover_stuck >= _RECOVER_STUCK_INTERVAL_SECONDS:
                try:
                    await recover_stuck_jobs()
                except Exception as exc:
                    logger.warning("Pemulihan stuck jobs gagal: %s", exc)
                last_recover_stuck = current

            if is_leader:
                if (
                    settings.monitor_cs_enabled
                    and settings.monitor_cs_poll_enabled
                    and current - last_monitor_cs_poll >= 2.5
                ):
                    try:
                        async with SessionLocal() as db:
                            await poll_monitor_cs_events(db)
                    except Exception as exc:
                        logger.warning("Polling Monitor-CS events gagal: %s", exc)
                    last_monitor_cs_poll = current
                if settings.monitor_cs_enabled and current - last_monitor_cs_counters_sync >= 60:
                    try:
                        async with SessionLocal() as db:
                            await sync_monitor_cs_counters(db)
                    except Exception as exc:
                        logger.warning("Sinkronisasi counter Monitor-CS gagal: %s", exc)
                    last_monitor_cs_counters_sync = current
                if current - last_scheduler >= 30:
                    try:
                        await scheduler_tick()
                    except Exception:
                        logger.exception("Scheduler tick gagal")
                    last_scheduler = current
                if current - last_lm_rei_sync >= 120:
                    try:
                        from .services.lm_rei_prices import get_lm_rei_prices

                        async with SessionLocal() as db:
                            await get_lm_rei_prices(db=db, force_refresh=True)
                    except Exception as exc:
                        logger.warning("Sinkronisasi otomatis harga LM REI gagal: %s", exc)
                    last_lm_rei_sync = current
                if current - last_staff_sync >= 1800:
                    try:
                        async with SessionLocal() as db:
                            from .models import Setting

                            cfg_row = await db.get(Setting, "superadmin_customer_api")
                            sheet_url = (
                                cfg_row.value.get("staff_sheet_url")
                                if cfg_row and isinstance(cfg_row.value, dict)
                                else None
                            ) or DEFAULT_STAFF_SHEET_URL
                            await ensure_staff_directory_synced(db, sheet_url=sheet_url, max_age_minutes=30)
                            await sync_all_active_branches_staff(db)
                            await db.commit()
                    except Exception as exc:
                        logger.warning("Sinkronisasi otomatis data staff gagal: %s", exc)
                    last_staff_sync = current

            processed = False
            redis_healthy = False
            if hub.redis:
                try:
                    await ensure_stream_group(hub.redis)
                    if current - last_dispatch >= _DISPATCH_INTERVAL_SECONDS:
                        async with SessionLocal() as db:
                            await dispatch_pending_jobs(db, hub.redis)
                        last_dispatch = current
                    run_autoclaim = current - last_autoclaim >= _XAUTOCLAIM_INTERVAL_SECONDS
                    if run_autoclaim:
                        last_autoclaim = current
                    block_ms = (
                        _STREAM_BLOCK_LEADER_POLL_MS
                        if (is_leader and settings.monitor_cs_enabled and settings.monitor_cs_poll_enabled)
                        else _STREAM_BLOCK_IDLE_MS
                    )
                    processed = bool(
                        await process_stream_messages(
                            hub.redis,
                            consumer,
                            run_autoclaim=run_autoclaim,
                            block_ms=block_ms,
                        )
                    )
                    redis_healthy = True
                except RedisError:
                    logger.warning("Redis Streams tidak tersedia, menggunakan antrian PostgreSQL")
            if not processed and (not redis_healthy or current - last_pg_fallback >= _POSTGRES_FALLBACK_INTERVAL_SECONDS):
                try:
                    processed = await process_postgres_fallback()
                except Exception:
                    logger.exception("Pemrosesan antrian PostgreSQL gagal")
                last_pg_fallback = current

            if processed:
                await asyncio.sleep(0.02)
            elif not redis_healthy:
                await asyncio.sleep(1.0)
    finally:
        await leader.release()
        await hub.shutdown()


if __name__ == "__main__":
    asyncio.run(run())
