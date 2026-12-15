import re

from fastapi import APIRouter, Depends, Header, HTTPException, Query, Response, status
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from ...config import get_settings
from ...database import get_db
from ...models import Ticket, User
from ...schemas import KioskTicketCreate, KioskTicketReceipt
from ...security import get_current_user, resolve_user_branch
from ...services.branch_service import resolve_branch_wa_config
from ...services.crm_customers import lookup_and_cache_crm_customer_by_phone
from ...services.jobs import enqueue_branch_counter_updates, enqueue_realtime_event
from ...services.queue_service import create_ticket, enqueue_message, queue_metrics
from ...services.realtime import hub
from ...services.settings_service import get_settings_map, render_template
from ...services.shortener import shorten_url
from ...services.whatsapp import WaGatewayError, normalize_phone

router = APIRouter(prefix="/kiosk", tags=["Kiosk"])


@router.get("/customer-lookup")
async def lookup_customer(
    response: Response,
    phone: str = Query(min_length=4, max_length=32),
    branch: str | None = Query(default=None, min_length=2, max_length=24),
    user: User = Depends(get_current_user),
    db: AsyncSession = Depends(get_db),
):
    response.headers["Cache-Control"] = "private, no-store"
    branch_data = await resolve_user_branch(db, user, branch)
    clean_phone = "".join(ch for ch in phone if ch.isdigit())
    if len(clean_phone) < 6:
        return {"found": False, "customer_name": None}
    result = await db.execute(
        select(Ticket.customer_name)
        .where(
            Ticket.branch_id == branch_data.id,
            Ticket.phone.is_not(None),
            Ticket.customer_name.is_not(None),
            Ticket.phone.ilike(f"%{clean_phone[-8:]}"),
        )
        .order_by(Ticket.created_at.desc())
        .limit(1)
    )
    name = result.scalar_one_or_none()
    if not name:
        name = await lookup_and_cache_crm_customer_by_phone(clean_phone)
    return {"found": bool(name), "customer_name": name}


@router.post("/tickets", response_model=KioskTicketReceipt, status_code=status.HTTP_201_CREATED)
async def create_kiosk_ticket(
    payload: KioskTicketCreate,
    branch: str | None = Query(default=None, min_length=2, max_length=24),
    idempotency_key: str | None = Header(default=None, alias="Idempotency-Key", max_length=128),
    user: User = Depends(get_current_user),
    db: AsyncSession = Depends(get_db),
):
    branch_data = await resolve_user_branch(db, user, branch)
    clean_idem = idempotency_key.strip() if idempotency_key else None
    idem_cache_key = f"antrian:idem:kiosk:{branch_data.code}:{clean_idem}" if clean_idem else None
    idem_lock_key = f"antrian:idem:lock:kiosk:{branch_data.code}:{clean_idem}" if clean_idem else None
    redis_client = hub.redis
    lock_acquired = False
    if idem_cache_key and redis_client is not None:
        try:
            cached_receipt = await redis_client.get(idem_cache_key)
            if cached_receipt:
                return KioskTicketReceipt.model_validate_json(cached_receipt)
            if idem_lock_key:
                lock_acquired = bool(await redis_client.set(idem_lock_key, "1", ex=15, nx=True))
                if not lock_acquired:
                    raise HTTPException(
                        status_code=status.HTTP_409_CONFLICT,
                        detail="Permintaan tiket dengan kunci idempotensi yang sama sedang diproses. Silakan coba sesaat lagi.",
                    )
        except HTTPException:
            raise
        except Exception:
            pass
    wa_phone: str | None = None
    if payload.phone:
        if re.search(r"[^\d\s+\-()]", payload.phone):
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Format nomor HP/WhatsApp tidak valid",
            )
        try:
            wa_phone = normalize_phone(payload.phone)
        except WaGatewayError as exc:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Format nomor HP/WhatsApp tidak valid (gunakan 10-15 digit nomor Indonesia)",
            ) from exc

    try:
        ticket = await create_ticket(
            db,
            payload.service_id,
            source="kiosk",
            branch_id=branch_data.id,
            customer_name=payload.customer_name,
            phone=wa_phone or payload.phone,
        )
        if wa_phone:
            wa_config = await resolve_branch_wa_config(db, branch_data)
            if wa_config:
                settings = await get_settings_map(db, branch_id=branch_data.id)
                position, estimate, _ = await queue_metrics(db, ticket)
                tracking_link = await shorten_url(f"{get_settings().effective_tracking_base_url}/t/{ticket.token}")
                wa_text = render_template(
                    settings["wa_templates"]["ticket"],
                    {
                        "nomor_antrian": ticket.ticket_code,
                        "kode": ticket.ticket_code,
                        "layanan": ticket.service.name,
                        "posisi": position,
                        "estimasi": estimate,
                        "link": tracking_link,
                        "nama": ticket.customer_name or wa_phone,
                        "hp": wa_phone,
                    },
                )
                await enqueue_message(
                    db,
                    branch_id=branch_data.id,
                    phone=wa_phone,
                    text=wa_text,
                    kind="ticket",
                    ticket_id=ticket.id,
                    unique_key=f"kiosk-ticket:{ticket.id}",
                )
        await enqueue_realtime_event(
            db,
            f"queue.{branch_data.code}.{ticket.service.code}",
            "queue.updated",
            {"ticket_code": ticket.ticket_code},
            branch_id=branch_data.id,
        )
        await enqueue_realtime_event(
            db,
            f"display.{branch_data.code}",
            "display.updated",
            {"ticket_code": ticket.ticket_code, "status": ticket.status.value},
            branch_id=branch_data.id,
        )
        await enqueue_branch_counter_updates(
            db,
            branch_data.id,
            {"ticket_code": ticket.ticket_code, "status": ticket.status.value},
        )
        await db.commit()
        await db.refresh(ticket, ["service", "branch"])
        receipt = KioskTicketReceipt(
            ticket_code=ticket.ticket_code,
            service_name=ticket.service.name,
            branch_name=ticket.branch.name,
            queued_at=ticket.queued_at,
            token=ticket.token,
            customer_name=ticket.customer_name,
            phone=ticket.phone,
        )
        if idem_cache_key and redis_client is not None:
            try:
                await redis_client.setex(idem_cache_key, 120, receipt.model_dump_json())
            except Exception:
                pass
        return receipt
    finally:
        if lock_acquired and idem_lock_key and redis_client is not None:
            try:
                await redis_client.delete(idem_lock_key)
            except Exception:
                pass
