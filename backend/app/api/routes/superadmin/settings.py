from urllib.parse import urlsplit

from ....services.video import is_youtube_host, normalize_youtube_url
from ..media import ingest_external_media_url
from .common import *


@router.get("/whatsapp-overview", response_model=SuperadminWaOverviewResponse)
async def get_whatsapp_overview(
    _user: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    from ....services.branch_service import resolve_branch_wa_config

    settings = get_settings()
    branches = (await db.execute(select(Branch).order_by(Branch.name))).scalars().all()

    wa_tickets_rows = (
        await db.execute(
            select(Ticket.branch_id, func.count())
            .where(Ticket.phone.is_not(None), Ticket.phone != "")
            .group_by(Ticket.branch_id)
        )
    ).all()
    wa_tickets_map = {row[0]: int(row[1]) for row in wa_tickets_rows}

    msg_rows = (
        await db.execute(
            select(
                WaMessage.branch_id,
                WaMessage.direction,
                WaMessage.delivery_status,
                WaMessage.kind,
                func.count(),
            ).group_by(WaMessage.branch_id, WaMessage.direction, WaMessage.delivery_status, WaMessage.kind)
        )
    ).all()

    sent_statuses = {DeliveryStatus.SENT, DeliveryStatus.DELIVERED, DeliveryStatus.READ}
    pending_statuses = {DeliveryStatus.PENDING, DeliveryStatus.QUEUED}

    total_outbound = 0
    total_inbound = 0
    outbound_sent = 0
    outbound_pending = 0
    outbound_failed = 0
    kind_stats: dict[str, dict[str, int]] = {}
    branch_msg_stats: dict[uuid.UUID, dict[str, int]] = {}

    for branch_id, direction, delivery_status, kind, count_val in msg_rows:
        cnt = int(count_val)
        b_stat = branch_msg_stats.setdefault(
            branch_id,
            {"outbound_total": 0, "outbound_sent": 0, "outbound_failed": 0, "inbound_total": 0},
        )
        if direction == MessageDirection.INBOUND:
            total_inbound += cnt
            b_stat["inbound_total"] += cnt
        else:
            total_outbound += cnt
            b_stat["outbound_total"] += cnt
            k_stat = kind_stats.setdefault(kind or "lainnya", {"total": 0, "sent": 0, "failed": 0})
            k_stat["total"] += cnt
            if delivery_status in sent_statuses:
                outbound_sent += cnt
                b_stat["outbound_sent"] += cnt
                k_stat["sent"] += cnt
            elif delivery_status in pending_statuses:
                outbound_pending += cnt
            elif delivery_status == DeliveryStatus.FAILED:
                outbound_failed += cnt
                b_stat["outbound_failed"] += cnt
                k_stat["failed"] += cnt

    branch_items: list[SuperadminWaBranchUsage] = []
    for branch in branches:
        resolved = await resolve_branch_wa_config(db, branch)
        direct = bool(resolved)
        b_stat = branch_msg_stats.get(
            branch.id,
            {"outbound_total": 0, "outbound_sent": 0, "outbound_failed": 0, "inbound_total": 0},
        )
        branch_items.append(
            SuperadminWaBranchUsage(
                branch_id=branch.id,
                branch_code=branch.code,
                branch_name=branch.name,
                active=branch.active,
                direct_configured=direct,
                effective_wa_number=resolved.wa_number if resolved else "",
                effective_phone_number_id=resolved.phone_number_id if resolved else "",
                using_central_fallback=False,
                wa_tickets=wa_tickets_map.get(branch.id, 0),
                wa_sessions=0,
                outbound_total=b_stat["outbound_total"],
                outbound_sent=b_stat["outbound_sent"],
                outbound_failed=b_stat["outbound_failed"],
                inbound_total=b_stat["inbound_total"],
            )
        )

    by_kind = [
        SuperadminWaKindCount(kind=k, total=v["total"], sent=v["sent"], failed=v["failed"])
        for k, v in sorted(kind_stats.items(), key=lambda item: -item[1]["total"])
    ]

    return SuperadminWaOverviewResponse(
        server_enabled=False,
        server_api_base_url="",
        server_wa_number="",
        server_phone_number_id="",
        total_wa_tickets=sum(wa_tickets_map.values()),
        total_wa_sessions=0,
        total_outbound=total_outbound,
        total_inbound=total_inbound,
        outbound_sent=outbound_sent,
        outbound_pending=outbound_pending,
        outbound_failed=outbound_failed,
        by_kind=by_kind,
        branches=branch_items,
    )


async def _build_wa_templates_response(
    db: AsyncSession, branch_id: uuid.UUID | None
) -> SuperadminWaTemplatesRead:
    is_override = False
    if branch_id is not None:
        branch = await db.get(Branch, branch_id)
        if not branch:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Cabang tidak ditemukan")
        is_override = bool(
            await db.get(BranchSetting, (branch_id, "wa_templates"))
            or await db.get(BranchSetting, (branch_id, "wa_meta_templates"))
        )
    settings_map = await get_settings_map(db, branch_id=branch_id)
    defaults = dict(DEFAULT_SETTINGS["wa_templates"])
    raw_templates = settings_map.get("wa_templates")
    templates = {**defaults, **(raw_templates if isinstance(raw_templates, dict) else {})}
    meta_defaults = dict(DEFAULT_SETTINGS["wa_meta_templates"])
    raw_meta = settings_map.get("wa_meta_templates")
    meta_templates = {**meta_defaults, **(raw_meta if isinstance(raw_meta, dict) else {})}
    return SuperadminWaTemplatesRead(
        branch_id=branch_id,
        is_branch_override=is_override,
        templates=templates,
        defaults=defaults,
        meta_templates=meta_templates,
    )


@router.get("/wa-templates", response_model=SuperadminWaTemplatesRead)
async def get_superadmin_wa_templates(
    branch_id: uuid.UUID | None = Query(default=None),
    _user: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    return await _build_wa_templates_response(db, branch_id)


@router.put("/wa-templates", response_model=SuperadminWaTemplatesRead)
async def update_superadmin_wa_templates(
    payload: SuperadminWaTemplatesUpdate,
    actor: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    branch_id = payload.branch_id
    branch_code: str | None = None
    if branch_id is not None:
        branch = await db.get(Branch, branch_id)
        if not branch:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Cabang tidak ditemukan")
        branch_code = branch.code

    defaults = dict(DEFAULT_SETTINGS["wa_templates"])
    meta_defaults = dict(DEFAULT_SETTINGS["wa_meta_templates"])
    if payload.reset_to_default:
        if branch_id is not None:
            for key in ("wa_templates", "wa_meta_templates"):
                existing_override = await db.get(BranchSetting, (branch_id, key))
                if existing_override:
                    await db.delete(existing_override)
        else:
            await set_settings(db, {"wa_templates": defaults, "wa_meta_templates": meta_defaults})
    else:
        incoming = payload.templates
        if not isinstance(incoming, dict) or any(
            not isinstance(incoming.get(key), str) or not incoming[key].strip()
            for key in defaults
        ):
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Semua template WhatsApp wajib diisi",
            )
        merged = {key: incoming[key].strip() for key in defaults}
        updates: dict[str, Any] = {"wa_templates": merged}
        if isinstance(payload.meta_templates, dict):
            updates["wa_meta_templates"] = {
                key: str(payload.meta_templates.get(key) or "").strip()
                for key in meta_defaults
            }
        await set_settings(db, updates, branch_id=branch_id)

    await record_activity(
        db,
        actor=actor,
        branch_id=branch_id,
        action="wa_templates.updated",
        entity_type="settings",
        entity_id=branch_id,
        summary=(
            f"Template WhatsApp cabang {branch_code} diperbarui"
            if branch_code
            else "Template WhatsApp global diperbarui"
        ),
        metadata={"branch_id": str(branch_id) if branch_id else None, "reset": payload.reset_to_default},
    )
    await db.commit()
    return await _build_wa_templates_response(db, branch_id)


async def _validate_superadmin_video_url(value: str, db: AsyncSession) -> str:
    url = value.strip()
    if len(url) > 2048:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="URL video terlalu panjang")
    if not url:
        return ""
    local_match = re.fullmatch(r"/api/media/([a-f0-9]{32}\.(?:mp4|webm))", url)
    if local_match:
        filename = local_match.group(1)
        asset = await db.scalar(select(MediaAsset).where(MediaAsset.filename == filename))
        if not asset:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Video upload tidak ditemukan")
        return url
    youtube_url = normalize_youtube_url(url)
    if youtube_url:
        return youtube_url
    if is_youtube_host(url):
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="URL YouTube tidak valid")
    try:
        parsed = urlsplit(url)
        hostname = parsed.hostname
        _ = parsed.port
    except ValueError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="URL video tidak valid") from exc
    local_host = hostname in {"localhost", "127.0.0.1", "::1"}
    if not hostname or parsed.username or parsed.password:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="URL video tidak valid")
    if parsed.scheme != "https" and not (parsed.scheme == "http" and local_host):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="URL video harus menggunakan HTTPS, YouTube, atau file video yang diunggah",
        )
    return url


async def _build_tv_video_response(
    db: AsyncSession, branch_id: uuid.UUID | None
) -> SuperadminTvVideoRead:
    is_override = False
    if branch_id is not None:
        branch = await db.get(Branch, branch_id)
        if not branch:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Cabang tidak ditemukan")
        for key in ("tv_video_enabled", "tv_video_url", "tv_video_title"):
            if await db.get(BranchSetting, (branch_id, key)):
                is_override = True
                break
    settings_map = await get_settings_map(db, branch_id=branch_id)
    return SuperadminTvVideoRead(
        branch_id=branch_id,
        is_branch_override=is_override,
        enabled=bool(settings_map.get("tv_video_enabled", False)),
        url=str(settings_map.get("tv_video_url") or ""),
        title=str(settings_map.get("tv_video_title") or DEFAULT_SETTINGS["tv_video_title"]),
    )


@router.get("/tv-video", response_model=SuperadminTvVideoRead)
async def get_superadmin_tv_video(
    branch_id: uuid.UUID | None = Query(default=None),
    _user: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    return await _build_tv_video_response(db, branch_id)


@router.put("/tv-video", response_model=SuperadminTvVideoRead)
async def update_superadmin_tv_video(
    payload: SuperadminTvVideoUpdate,
    actor: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    branch_id = payload.branch_id
    target_branches: list[Branch] = []
    branch_code: str | None = None
    if branch_id is not None:
        branch = await db.get(Branch, branch_id)
        if not branch:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Cabang tidak ditemukan")
        branch_code = branch.code
        target_branches = [branch]
    else:
        target_branches = list((await db.execute(select(Branch).where(Branch.active.is_(True)))).scalars())

    if payload.reset_to_default:
        if branch_id is not None:
            for key in ("tv_video_enabled", "tv_video_url", "tv_video_title"):
                existing = await db.get(BranchSetting, (branch_id, key))
                if existing:
                    await db.delete(existing)
        else:
            await set_settings(
                db,
                {
                    "tv_video_enabled": False,
                    "tv_video_url": "",
                    "tv_video_title": str(DEFAULT_SETTINGS["tv_video_title"]),
                },
            )
    else:
        clean_url = await _validate_superadmin_video_url(payload.url, db)
        if clean_url.startswith("https://") and not is_youtube_host(clean_url):
            clean_url = await ingest_external_media_url(
                clean_url,
                actor=actor,
                branch_id=branch_id,
                db=db,
            )
        clean_title = payload.title.strip()
        if len(clean_title) > 120:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Judul video maksimal 120 karakter",
            )
        if payload.enabled and not clean_url:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="URL video wajib diisi jika video aktif",
            )
        await set_settings(
            db,
            {
                "tv_video_enabled": bool(payload.enabled),
                "tv_video_url": clean_url,
                "tv_video_title": clean_title or str(DEFAULT_SETTINGS["tv_video_title"]),
            },
            branch_id=branch_id,
        )

    await record_activity(
        db,
        actor=actor,
        branch_id=branch_id,
        action="tv_video.updated",
        entity_type="settings",
        entity_id=branch_id,
        summary=(
            f"Video TV cabang {branch_code} diperbarui"
            if branch_code
            else "Video TV global diperbarui"
        ),
        metadata={"branch_id": str(branch_id) if branch_id else None, "reset": payload.reset_to_default},
    )
    for target in target_branches:
        await enqueue_realtime_event(
            db,
            f"display.{target.code}",
            "display.updated",
            {},
            branch_id=target.id,
        )
    await db.commit()
    return await _build_tv_video_response(db, branch_id)


async def _build_queue_automation_response(
    db: AsyncSession, branch_id: uuid.UUID | None
) -> SuperadminQueueAutomationRead:
    is_override = False
    if branch_id is not None:
        branch = await db.get(Branch, branch_id)
        if not branch:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Cabang tidak ditemukan")
        for key in ("reminder_enabled", "reminder_threshold", "qr_ttl_seconds", "session_ttl_seconds"):
            if await db.get(BranchSetting, (branch_id, key)):
                is_override = True
                break
    settings_map = await get_settings_map(db, branch_id=branch_id)
    return SuperadminQueueAutomationRead(
        branch_id=branch_id,
        is_branch_override=is_override,
        reminder_enabled=bool(settings_map.get("reminder_enabled", DEFAULT_SETTINGS["reminder_enabled"])),
        reminder_threshold=int(settings_map.get("reminder_threshold", DEFAULT_SETTINGS["reminder_threshold"])),
        qr_ttl_seconds=int(settings_map.get("qr_ttl_seconds", DEFAULT_SETTINGS["qr_ttl_seconds"])),
        session_ttl_seconds=int(settings_map.get("session_ttl_seconds", DEFAULT_SETTINGS["session_ttl_seconds"])),
    )


@router.get("/queue-automation", response_model=SuperadminQueueAutomationRead)
async def get_superadmin_queue_automation(
    branch_id: uuid.UUID | None = Query(default=None),
    _user: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    return await _build_queue_automation_response(db, branch_id)


@router.put("/queue-automation", response_model=SuperadminQueueAutomationRead)
async def update_superadmin_queue_automation(
    payload: SuperadminQueueAutomationUpdate,
    actor: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    branch_id = payload.branch_id
    branch_code: str | None = None
    if branch_id is not None:
        branch = await db.get(Branch, branch_id)
        if not branch:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Cabang tidak ditemukan")
        branch_code = branch.code

    if payload.reset_to_default:
        if branch_id is not None:
            for key in ("reminder_enabled", "reminder_threshold", "qr_ttl_seconds", "session_ttl_seconds"):
                existing = await db.get(BranchSetting, (branch_id, key))
                if existing:
                    await db.delete(existing)
        else:
            await set_settings(
                db,
                {
                    "reminder_enabled": bool(DEFAULT_SETTINGS["reminder_enabled"]),
                    "reminder_threshold": int(DEFAULT_SETTINGS["reminder_threshold"]),
                    "qr_ttl_seconds": int(DEFAULT_SETTINGS.get("qr_ttl_seconds", 300)),
                    "session_ttl_seconds": int(DEFAULT_SETTINGS.get("session_ttl_seconds", 600)),
                },
            )
    else:
        for label, value, minimum, maximum in (
            ("Ambang pengingat", payload.reminder_threshold, 1, 20),
            ("Masa berlaku QR", payload.qr_ttl_seconds, 30, 3600),
            ("Masa berlaku sesi", payload.session_ttl_seconds, 60, 3600),
        ):
            if not minimum <= value <= maximum:
                raise HTTPException(
                    status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                    detail=f"{label} harus antara {minimum} dan {maximum}",
                )
        await set_settings(
            db,
            {
                "reminder_enabled": bool(payload.reminder_enabled),
                "reminder_threshold": payload.reminder_threshold,
                "qr_ttl_seconds": payload.qr_ttl_seconds,
                "session_ttl_seconds": payload.session_ttl_seconds,
            },
            branch_id=branch_id,
        )

    await record_activity(
        db,
        actor=actor,
        branch_id=branch_id,
        action="queue_automation.updated",
        entity_type="settings",
        entity_id=branch_id,
        summary=(
            f"Otomasi QR & pengingat cabang {branch_code} diperbarui"
            if branch_code
            else "Otomasi QR & pengingat global diperbarui"
        ),
        metadata={"branch_id": str(branch_id) if branch_id else None, "reset": payload.reset_to_default},
    )
    await db.commit()
    return await _build_queue_automation_response(db, branch_id)

