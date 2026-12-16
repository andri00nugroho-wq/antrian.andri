import uuid

from fastapi import APIRouter, Body, Depends, HTTPException, Query, status
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import selectinload

from ...database import get_db
from ...models import Counter, Ticket, TicketStatus, User, UserRole
from ...schemas import (
    ActionResponse,
    CounterDashboard,
    CounterPauseRequest,
    CounterPauseResponse,
    CrmTicketStatusRead,
    FinishTicketRequest,
    SkipTicketRequest,
    TicketRead,
)
from ...security import get_counter_user
from ...services.activity_service import record_activity, record_ticket_activity
from ...services.jobs import enqueue_realtime_event
from ...services.monitor_cs import (
    cancel_call_in_monitor_cs,
    clear_counter_monitor_state,
    get_counter_monitor_staff_name,
    get_ticket_monitor_status,
    is_counter_paused,
    poll_monitor_cs_events,
    push_call_to_monitor_cs,
    set_counter_paused,
    start_call_in_monitor_cs,
)
from ...services.queue_service import (
    call_next_ticket_for_counter,
    complete_ticket,
    enqueue_message,
    enqueue_waiting_reminders,
    expire_ticket_if_needed,
)
from ...services.queue_service import (
    enqueue_ticket_realtime_updates as enqueue_counter_update,
)
from ...services.settings_service import get_settings_map, render_template
from ...state_machine import transition, utcnow

router = APIRouter(prefix="/counters", tags=["Counters"])


async def load_ticket(db: AsyncSession, ticket_id: uuid.UUID, *, branch_id: uuid.UUID, serialize_counter: bool = False) -> Ticket:
    query = (
        select(Ticket)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter).selectinload(Counter.service))
        .where(Ticket.id == ticket_id, Ticket.branch_id == branch_id)
    )
    result = await db.execute(query)
    ticket = result.scalar_one_or_none()
    if not ticket:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Tiket tidak ditemukan")
    if serialize_counter and ticket.counter_id:
        counter = await db.scalar(
            select(Counter.id)
            .where(Counter.id == ticket.counter_id, Counter.branch_id == ticket.branch_id)
            .with_for_update()
        )
        if not counter:
            raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Counter tiket tidak valid")
    result = await db.execute(query.with_for_update().execution_options(populate_existing=True))
    return result.scalar_one()


def authorize_ticket(user: User, ticket: Ticket) -> None:
    if ticket.branch_id != user.branch_id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Tiket bukan milik cabang Anda")
    if user.role != UserRole.ADMIN and ticket.counter_id != user.counter_id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Tiket bukan milik counter Anda")


async def ensure_counter_not_paused(db: AsyncSession, counter_id: uuid.UUID | None) -> None:
    if counter_id and await is_counter_paused(db, counter_id):
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="Counter sedang dijeda. Klik Lanjutkan untuk melayani kembali.",
        )


async def ensure_no_other_active(db: AsyncSession, ticket: Ticket) -> None:
    if not ticket.counter_id:
        return
    result = await db.execute(
        select(Ticket).where(
            Ticket.branch_id == ticket.branch_id,
            Ticket.counter_id == ticket.counter_id,
            Ticket.status.in_([TicketStatus.CALLED, TicketStatus.SERVING]),
            Ticket.id != ticket.id,
        )
    )
    for other in result.scalars():
        if await expire_ticket_if_needed(db, other):
            continue
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Counter masih memiliki tiket aktif")


@router.get("/mine", response_model=CounterDashboard)
async def my_counter(
    counter_id: uuid.UUID | None = Query(default=None),
    service_id: uuid.UUID | None = Query(default=None),
    all_services: bool = Query(default=False),
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    selected_id = counter_id if user.role == UserRole.ADMIN and counter_id else user.counter_id
    if not selected_id:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="Pilih counter terlebih dahulu")
    result = await db.execute(
        select(Counter)
        .options(selectinload(Counter.service))
        .where(Counter.id == selected_id, Counter.branch_id == user.branch_id, Counter.active)
        .with_for_update()
    )
    counter = result.scalar_one_or_none()
    if not counter:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak tersedia")
    await ensure_counter_not_paused(db, counter.id)
    active_result = await db.execute(
        select(Ticket)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter).selectinload(Counter.service))
        .where(
            Ticket.branch_id == user.branch_id,
            Ticket.counter_id == counter.id,
            Ticket.status.in_([TicketStatus.CALLED, TicketStatus.SERVING]),
        )
        .order_by(Ticket.called_at.desc())
        .limit(1)
    )
    waiting_query = (
        select(Ticket)
        .options(selectinload(Ticket.service))
        .where(Ticket.branch_id == user.branch_id, Ticket.status == TicketStatus.WAITING)
    )
    if service_id:
        waiting_query = waiting_query.where(Ticket.service_id == service_id).order_by(
            Ticket.queue_number, Ticket.queued_at, Ticket.id
        )
    elif all_services or not counter.service_id:
        waiting_query = waiting_query.order_by(Ticket.queued_at, Ticket.id)
    else:
        waiting_query = waiting_query.where(Ticket.service_id == counter.service_id).order_by(
            Ticket.queue_number, Ticket.queued_at, Ticket.id
        )
    waiting_result = await db.execute(waiting_query.limit(50))
    return CounterDashboard(
        counter=counter,
        active_ticket=active_result.scalar_one_or_none(),
        waiting=waiting_result.scalars().all(),
        paused=await is_counter_paused(db, counter.id),
        monitor_cs_staff_name=await get_counter_monitor_staff_name(db, counter.id),
    )


@router.post("/{counter_id}/pause", response_model=CounterPauseResponse)
async def pause_counter(
    counter_id: uuid.UUID,
    payload: CounterPauseRequest,
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    if user.role != UserRole.ADMIN and user.counter_id != counter_id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Anda hanya dapat mengoperasikan counter sendiri")
    counter = await db.scalar(select(Counter).where(Counter.id == counter_id, Counter.branch_id == user.branch_id, Counter.active))
    if not counter:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak tersedia")
    paused = await set_counter_paused(db, counter.id, payload.paused)
    await record_activity(
        db,
        actor=user,
        branch_id=user.branch_id,
        action="counter.paused" if paused else "counter.resumed",
        entity_type="counter",
        entity_id=str(counter.id),
        summary=f"{counter.name} {'dijeda' if paused else 'dilanjutkan'} oleh {user.name}",
    )
    await db.commit()
    return CounterPauseResponse(
        counter_id=counter.id,
        paused=paused,
        message="Counter dijeda (auto-call dinonaktifkan sementara)" if paused else "Counter aktif kembali",
    )


@router.post("/{counter_id}/call-next", response_model=ActionResponse)
async def call_next(
    counter_id: uuid.UUID,
    service_id: uuid.UUID | None = Query(default=None),
    all_services: bool = Query(default=False),
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    if user.role != UserRole.ADMIN and user.counter_id != counter_id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Anda hanya dapat mengoperasikan counter sendiri")
    result = await db.execute(
        select(Counter).where(Counter.id == counter_id, Counter.branch_id == user.branch_id, Counter.active).with_for_update()
    )
    counter = result.scalar_one_or_none()
    if not counter:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak tersedia")
    await ensure_counter_not_paused(db, counter.id)
    active_result = await db.execute(
        select(Ticket.id).where(
            Ticket.branch_id == user.branch_id,
            Ticket.counter_id == counter.id,
            Ticket.status.in_([TicketStatus.CALLED, TicketStatus.SERVING]),
        )
    )
    if active_result.scalar_one_or_none():
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Selesaikan atau lewati tiket aktif terlebih dahulu")
    ticket = await call_next_ticket_for_counter(
        db,
        branch_id=user.branch_id,
        counter=counter,
        service_id=service_id,
        all_services=all_services,
        actor=user,
    )
    if not ticket:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Belum ada antrian berikutnya")
    await db.commit()
    await db.refresh(ticket, ["service", "counter"])
    return ActionResponse(ticket=TicketRead.model_validate(ticket), message=f"Nomor {ticket.ticket_code} dipanggil")


async def recall(ticket_id: uuid.UUID, user: User = Depends(get_counter_user), db: AsyncSession = Depends(get_db)):
    ticket = await load_ticket(db, ticket_id, branch_id=user.branch_id, serialize_counter=True)
    authorize_ticket(user, ticket)
    await ensure_counter_not_paused(db, ticket.counter_id)
    await ensure_no_other_active(db, ticket)
    if ticket.status == TicketStatus.CALLED:
        if ticket.call_count >= 3:
            raise HTTPException(
                status_code=status.HTTP_409_CONFLICT,
                detail="Batas pemanggilan maksimal 3 kali sudah tercapai",
            )
        ticket.call_count += 1
        ticket.called_at = utcnow()
    elif ticket.status == TicketStatus.SKIPPED:
        transition(ticket, TicketStatus.CALLED, user_id=user.id)
    else:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Tiket tidak dapat dipanggil ulang")
    await record_ticket_activity(
        db,
        ticket,
        actor=user,
        action="ticket.recalled",
        summary=f"Tiket {ticket.ticket_code} dipanggil ulang",
    )
    if ticket.phone:
        settings = await get_settings_map(db, branch_id=ticket.branch_id)
        text = render_template(
            settings["wa_templates"]["called"],
            {
                "nomor_antrian": ticket.ticket_code,
                "kode": ticket.ticket_code,
                "nama": ticket.customer_name or ticket.phone or ticket.ticket_code,
                "loket": ticket.counter.name if ticket.counter else "counter",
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
    await enqueue_counter_update(db, ticket)
    await enqueue_realtime_event(
        db,
        f"display.{ticket.branch.code}",
        "ticket.called",
        {"ticket_code": ticket.ticket_code, "counter_name": ticket.counter.name if ticket.counter else None},
        branch_id=ticket.branch_id,
    )
    await push_call_to_monitor_cs(db, ticket)
    await db.commit()
    return ActionResponse(ticket=TicketRead.model_validate(ticket), message=f"Nomor {ticket.ticket_code} dipanggil ulang")


async def skip(
    ticket_id: uuid.UUID,
    payload: SkipTicketRequest | None = Body(default=None),
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    ticket = await load_ticket(db, ticket_id, branch_id=user.branch_id)
    authorize_ticket(user, ticket)
    await ensure_counter_not_paused(db, ticket.counter_id)
    reason = (payload.reason or "").strip() if payload and payload.reason else ""
    transition(ticket, TicketStatus.SKIPPED)
    summary = f"Tiket {ticket.ticket_code} dilewati ({reason})" if reason else f"Tiket {ticket.ticket_code} dilewati"
    await record_ticket_activity(
        db,
        ticket,
        actor=user,
        action="ticket.skipped",
        summary=summary,
        metadata={"reason": reason} if reason else None,
    )
    await enqueue_waiting_reminders(db, branch_id=ticket.branch_id, service_id=ticket.service_id)
    await enqueue_counter_update(db, ticket)
    await clear_counter_monitor_state(ticket.counter_id)
    await cancel_call_in_monitor_cs(ticket.id)
    await db.commit()
    return ActionResponse(ticket=TicketRead.model_validate(ticket), message="Tiket ditandai dilewati")


async def start(ticket_id: uuid.UUID, user: User = Depends(get_counter_user), db: AsyncSession = Depends(get_db)):
    ticket = await load_ticket(db, ticket_id, branch_id=user.branch_id, serialize_counter=True)
    authorize_ticket(user, ticket)
    await ensure_counter_not_paused(db, ticket.counter_id)
    await ensure_no_other_active(db, ticket)
    transition(ticket, TicketStatus.SERVING, user_id=user.id)
    await record_ticket_activity(
        db,
        ticket,
        actor=user,
        action="ticket.started",
        summary=f"Pelayanan tiket {ticket.ticket_code} dimulai",
    )
    await enqueue_waiting_reminders(db, branch_id=ticket.branch_id, service_id=ticket.service_id)
    await enqueue_counter_update(db, ticket)
    await start_call_in_monitor_cs(db, ticket)
    await clear_counter_monitor_state(ticket.counter_id)
    await db.commit()
    return ActionResponse(ticket=TicketRead.model_validate(ticket), message="Pelayanan dimulai")


@router.get("/tickets/{ticket_id}/crm-status", response_model=CrmTicketStatusRead)
async def get_ticket_crm_status(
    ticket_id: uuid.UUID,
    sync: bool = Query(default=False),
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    ticket = await load_ticket(db, ticket_id, branch_id=user.branch_id)
    authorize_ticket(user, ticket)
    if sync:
        try:
            await poll_monitor_cs_events(db, force=True)
        except Exception:
            pass
    crm = await get_ticket_monitor_status(ticket)
    return CrmTicketStatusRead(
        enabled=crm.enabled,
        can_finish=crm.can_finish,
        status=crm.status,
        visit_status=crm.visit_status,
        visit_outcome=crm.visit_outcome,
        suggested_outcome=crm.suggested_outcome,
        message=crm.message,
    )


async def finish(
    ticket_id: uuid.UUID,
    payload: FinishTicketRequest | None = Body(default=None),
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    ticket = await load_ticket(db, ticket_id, branch_id=user.branch_id)
    authorize_ticket(user, ticket)
    await ensure_counter_not_paused(db, ticket.counter_id)
    is_price_inquiry = "tanya harga" in ((ticket.service.name if ticket.service else "") or "").lower()
    crm = await get_ticket_monitor_status(ticket)
    if crm.enabled and not crm.can_finish and not is_price_inquiry:
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail=crm.message
            or "Layanan di Monitor-CS belum selesai. Selesaikan transaksi di Monitor-CS, atau gunakan 'Customer tidak jadi / Batalkan' jika transaksi dibatalkan.",
        )
    outcome = payload.transaction_outcome if payload else "transacted"
    await complete_ticket(db, ticket, outcome=outcome, actor=user)
    await clear_counter_monitor_state(ticket.counter_id)
    await db.commit()
    return ActionResponse(ticket=TicketRead.model_validate(ticket), message="Berhasil, pelayanan selesai.")


async def cancel_service(
    ticket_id: uuid.UUID,
    payload: SkipTicketRequest | None = Body(default=None),
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    ticket = await load_ticket(db, ticket_id, branch_id=user.branch_id)
    authorize_ticket(user, ticket)
    await ensure_counter_not_paused(db, ticket.counter_id)
    reason = (payload.reason or "").strip() if payload and payload.reason else "Customer tidak jadi"
    ticket.transaction_outcome = "no_transaction"
    if not ticket.xrf_result:
        ticket.xrf_result = f"Tidak jadi: {reason}"
    transition(ticket, TicketStatus.CANCELLED)
    await record_ticket_activity(
        db,
        ticket,
        actor=user,
        action="ticket.cancelled",
        summary=f"Pelayanan tiket {ticket.ticket_code} dibatalkan ({reason})",
        metadata={"reason": reason, "transaction_outcome": "no_transaction"},
    )
    await enqueue_waiting_reminders(db, branch_id=ticket.branch_id, service_id=ticket.service_id)
    await enqueue_counter_update(db, ticket)
    await clear_counter_monitor_state(ticket.counter_id)
    await cancel_call_in_monitor_cs(ticket.id)
    await db.commit()
    return ActionResponse(
        ticket=TicketRead.model_validate(ticket),
        message=f"Pelayanan dibatalkan ({reason})",
    )
