import re
import uuid
from datetime import date, time
from urllib.parse import urlsplit

from fastapi import APIRouter, Depends, HTTPException, Query, status
from sqlalchemy import func, or_, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import selectinload

from ...config import get_settings
from ...database import get_db
from ...models import (
    Counter,
    Job,
    JobStatus,
    MediaAsset,
    Service,
    Ticket,
    TicketStatus,
    User,
    UserRole,
)
from ...schemas import (
    CounterCreate,
    CounterRead,
    CounterUpdate,
    JobListResponse,
    JobRead,
    ServiceCreate,
    ServiceRead,
    ServiceUpdate,
    SettingsUpdate,
    StaffDirectoryEntryRead,
    StaffDirectoryListResponse,
    TicketAdminRead,
    TicketListResponse,
    UserCreate,
    UserRead,
    UserUpdate,
    XrfUpdate,
)
from ...security import BranchScope, get_branch_scope, hash_password, require_admin
from ...services.activity_service import record_activity
from ...services.branch_service import STANDARD_SERVICE_NAMES
from ...services.jobs import enqueue_realtime_event, retry_failed_job
from ...services.settings_service import DEFAULT_SETTINGS, get_settings_map, set_settings
from ...services.video import is_youtube_host, normalize_youtube_url

router = APIRouter(prefix="/admin", tags=["Admin"], dependencies=[Depends(require_admin)])


def validate_standard_service(code: str, name: str) -> None:
    if STANDARD_SERVICE_NAMES.get(code.upper()) != name:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Katalog hanya menerima BELI, JUAL, CEK BARANG, dan TANYA HARGA",
        )


async def validate_video_url(value: object, scope: BranchScope, db: AsyncSession) -> str:
    if not isinstance(value, str):
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="URL video harus berupa teks")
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
        if scope.user.role != UserRole.SUPERADMIN and asset.branch_id not in {None, scope.branch.id}:
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Video milik cabang lain")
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
            detail="URL video harus menggunakan HTTPS, atau HTTP hanya untuk localhost",
        )
    return url


@router.get("/services", response_model=list[ServiceRead])
async def list_services(scope: BranchScope = Depends(get_branch_scope), db: AsyncSession = Depends(get_db)):
    result = await db.execute(
        select(Service).where(Service.branch_id == scope.branch.id).order_by(Service.sort_order, Service.code)
    )
    return result.scalars().all()


@router.post("/services", response_model=ServiceRead, status_code=status.HTTP_201_CREATED)
async def create_service(
    payload: ServiceCreate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    validate_standard_service(payload.code, payload.name)
    service = Service(**payload.model_dump(), branch_id=scope.branch.id)
    service.code = service.code.upper()
    db.add(service)
    try:
        await db.flush()
        await record_activity(
            db,
            actor=scope.user,
            branch_id=scope.branch.id,
            action="service.created",
            entity_type="service",
            entity_id=service.id,
            summary=f"Layanan {service.code} - {service.name} dibuat",
            metadata={"code": service.code, "name": service.name},
        )
        await db.commit()
    except IntegrityError:
        await db.rollback()
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Layanan sudah tersedia di cabang") from None
    await db.refresh(service)
    return service


@router.patch("/services/{service_id}", response_model=ServiceRead)
async def update_service(
    service_id: uuid.UUID,
    payload: ServiceUpdate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    service = await db.scalar(select(Service).where(Service.id == service_id, Service.branch_id == scope.branch.id))
    if not service:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak ditemukan")
    values = payload.model_dump(exclude_unset=True)
    if any(value is None for value in values.values()):
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Field layanan tidak boleh null")
    if "code" in values:
        values["code"] = values["code"].upper()
    validate_standard_service(values.get("code", service.code), values.get("name", service.name))
    for key, value in values.items():
        setattr(service, key, value)
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="service.updated",
        entity_type="service",
        entity_id=service.id,
        summary=f"Layanan {service.code} - {service.name} diperbarui",
        metadata={"changed_fields": sorted(values)},
    )
    try:
        await db.commit()
    except IntegrityError:
        await db.rollback()
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Kode layanan sudah digunakan") from None
    await db.refresh(service)
    return service


@router.delete("/services/{service_id}", status_code=status.HTTP_204_NO_CONTENT)
async def delete_service(
    service_id: uuid.UUID,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    service = await db.scalar(select(Service).where(Service.id == service_id, Service.branch_id == scope.branch.id))
    if not service:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak ditemukan")
    if service.code in STANDARD_SERVICE_NAMES:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Layanan standar tidak dapat dihapus; nonaktifkan jika perlu")
    used = await db.scalar(
        select(func.count()).select_from(Ticket).where(Ticket.branch_id == scope.branch.id, Ticket.service_id == service_id)
    )
    if used:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Layanan sudah memiliki riwayat tiket; nonaktifkan saja")
    assigned = await db.scalar(
        select(func.count()).select_from(Counter).where(Counter.branch_id == scope.branch.id, Counter.service_id == service_id)
    )
    if assigned:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Layanan masih digunakan counter; nonaktifkan saja")
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="service.deleted",
        entity_type="service",
        entity_id=service.id,
        summary=f"Layanan {service.code} - {service.name} dihapus",
        metadata={"code": service.code, "name": service.name},
    )
    await db.delete(service)
    await db.commit()


@router.get("/counters", response_model=list[CounterRead])
async def list_counters(scope: BranchScope = Depends(get_branch_scope), db: AsyncSession = Depends(get_db)):
    query = (
        select(Counter)
        .where(Counter.branch_id == scope.branch.id)
        .options(selectinload(Counter.service))
        .order_by(Counter.name)
    )
    if scope.user.role != UserRole.SUPERADMIN:
        query = query.where(Counter.active.is_(True))
    result = await db.execute(query)
    return result.scalars().all()


@router.get("/counters/source")
async def counter_source(_scope: BranchScope = Depends(get_branch_scope)):
    return {"source": "monitor_cs" if get_settings().monitor_cs_enabled else "local"}


def ensure_counter_is_locally_managed() -> None:
    if get_settings().monitor_cs_enabled:
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="Counter dikelola melalui Monitor-CS; perubahan lokal tidak diizinkan.",
        )


@router.post("/counters", response_model=CounterRead, status_code=status.HTTP_201_CREATED)
async def create_counter(
    payload: CounterCreate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    if scope.user.role != UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akun cabang tidak dapat menambah counter")
    ensure_counter_is_locally_managed()
    if payload.service_id:
        service = await db.scalar(
            select(Service).where(Service.id == payload.service_id, Service.branch_id == scope.branch.id)
        )
        if not service:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak ditemukan")
    counter = Counter(**payload.model_dump(), branch_id=scope.branch.id)
    db.add(counter)
    await db.flush()
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="counter.created",
        entity_type="counter",
        entity_id=counter.id,
        summary=f"Counter {counter.name} dibuat",
        metadata={"service_id": str(counter.service_id) if counter.service_id else None},
    )
    await db.commit()
    await db.refresh(counter, ["service"])
    return counter


@router.patch("/counters/{counter_id}", response_model=CounterRead)
async def update_counter(
    counter_id: uuid.UUID,
    payload: CounterUpdate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    if scope.user.role != UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akun cabang tidak dapat mengubah counter")
    ensure_counter_is_locally_managed()
    counter = await db.scalar(select(Counter).where(Counter.id == counter_id, Counter.branch_id == scope.branch.id))
    if not counter:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak ditemukan")
    values = payload.model_dump(exclude_unset=True)
    if values.get("service_id"):
        service = await db.scalar(
            select(Service).where(Service.id == values["service_id"], Service.branch_id == scope.branch.id)
        )
        if not service:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak ditemukan")
    for key, value in values.items():
        setattr(counter, key, value)
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="counter.updated",
        entity_type="counter",
        entity_id=counter.id,
        summary=f"Counter {counter.name} diperbarui",
        metadata={"changed_fields": sorted(values)},
    )
    await db.commit()
    await db.refresh(counter, ["service"])
    return counter


@router.delete("/counters/{counter_id}", status_code=status.HTTP_204_NO_CONTENT)
async def delete_counter(
    counter_id: uuid.UUID,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    if scope.user.role != UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akun cabang tidak dapat menghapus counter")
    ensure_counter_is_locally_managed()
    counter = await db.scalar(select(Counter).where(Counter.id == counter_id, Counter.branch_id == scope.branch.id))
    if not counter:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak ditemukan")
    used = await db.scalar(
        select(func.count()).select_from(Ticket).where(Ticket.branch_id == scope.branch.id, Ticket.counter_id == counter_id)
    )
    assigned = await db.scalar(
        select(func.count()).select_from(User).where(User.branch_id == scope.branch.id, User.counter_id == counter_id)
    )
    if used or assigned:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Counter masih digunakan; nonaktifkan saja")
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="counter.deleted",
        entity_type="counter",
        entity_id=counter.id,
        summary=f"Counter {counter.name} dihapus",
    )
    await db.delete(counter)
    await db.commit()


@router.get("/staff", response_model=list[UserRead])
async def list_staff(scope: BranchScope = Depends(get_branch_scope), db: AsyncSession = Depends(get_db)):
    from ...services.staff_directory import sync_branch_staff_from_sheet

    sync_res = await sync_branch_staff_from_sheet(db, branch=scope.branch, refresh_sheet=False)
    if int(sync_res.get("created_count") or 0) > 0:
        await db.commit()
    result = await db.execute(
        select(User)
        .where(User.branch_id == scope.branch.id, User.role.in_([UserRole.ADMIN, UserRole.STAFF]))
        .order_by(User.name)
    )
    return result.scalars().all()


@router.get("/staff-directory", response_model=StaffDirectoryListResponse)
async def list_branch_staff_directory(
    search: str | None = Query(default=None, max_length=120),
    refresh: bool = Query(default=False),
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    from ...services.staff_directory import (
        StaffDirectoryError,
        branch_label_matches,
        get_staff_directory_entries,
    )

    try:
        source, synced_at, rows = await get_staff_directory_entries(force_refresh=refresh, max_age_minutes=30)
    except StaffDirectoryError:
        source, synced_at, rows = "api_unavailable", None, []

    term = (search or "").strip().lower()
    matched = []
    for row in rows:
        if not (
            branch_label_matches(scope.branch.name, row.branch_label)
            or branch_label_matches(scope.branch.code, row.branch_label)
        ):
            continue
        if term and not any(
            term in (val or "").lower()
            for val in (row.nip, row.name, row.position, row.sub_division, row.company, row.branch_label)
        ):
            continue
        matched.append(row)

    return StaffDirectoryListResponse(
        total=len(matched),
        limit=len(matched) or 1,
        offset=0,
        source=source,
        synced_at=synced_at,
        items=[
            StaffDirectoryEntryRead(
                nip=row.nip,
                name=row.name,
                branch_label=row.branch_label,
                company=row.company,
                sub_division=row.sub_division,
                position=row.position,
                employment_status=row.employment_status,
                phone=row.phone,
                email=row.email,
            )
            for row in matched
        ],
    )


@router.post("/staff", response_model=UserRead, status_code=status.HTTP_201_CREATED)
async def create_staff(
    payload: UserCreate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    if payload.role == UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="SUPERADMIN hanya dibuat dari dashboard pusat")
    if payload.branch_id and payload.branch_id != scope.branch.id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Pengguna harus berada di cabang aktif")
    if payload.counter_id:
        counter = await db.scalar(
            select(Counter).where(Counter.id == payload.counter_id, Counter.branch_id == scope.branch.id)
        )
        if not counter:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak ditemukan")
    user = User(
        name=payload.name,
        email=payload.email.lower(),
        password_hash=hash_password(payload.password),
        role=payload.role,
        branch_id=scope.branch.id,
        counter_id=payload.counter_id,
        active=payload.active,
    )
    db.add(user)
    await db.flush()
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="user.created",
        entity_type="user",
        entity_id=user.id,
        summary=f"Akun {user.role.value} {user.name} dibuat",
        metadata={"name": user.name, "email": user.email, "role": user.role.value},
    )
    await db.commit()
    await db.refresh(user, ["branch"])
    return user


async def ensure_branch_admin_remains(db: AsyncSession, user: User, values: dict) -> None:
    resulting_role = values.get("role", user.role)
    resulting_active = values.get("active", user.active)
    if user.role == UserRole.ADMIN and (resulting_role != UserRole.ADMIN or not resulting_active):
        remaining = await db.scalar(
            select(func.count())
            .select_from(User)
            .where(
                User.branch_id == user.branch_id,
                User.role == UserRole.ADMIN,
                User.active,
                User.id != user.id,
            )
        )
        if not remaining:
            raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Minimal satu admin aktif harus tersisa di cabang")


@router.patch("/staff/{user_id}", response_model=UserRead)
async def update_staff(
    user_id: uuid.UUID,
    payload: UserUpdate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    user = await db.scalar(
        select(User).where(
            User.id == user_id,
            User.branch_id == scope.branch.id,
            User.role.in_([UserRole.ADMIN, UserRole.STAFF]),
        )
    )
    if not user:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Pengguna tidak ditemukan")
    values = payload.model_dump(exclude_unset=True)
    if values.get("role") == UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="SUPERADMIN hanya dikelola dari dashboard pusat")
    if "branch_id" in values:
        requested_branch = values.pop("branch_id")
        if requested_branch != scope.branch.id:
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Pemindahan cabang hanya dilakukan SUPERADMIN")
    if values.get("active") is False and user.id == scope.user.id:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Tidak dapat menonaktifkan akun sendiri")
    if "role" in values and user.id == scope.user.id:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Tidak dapat mengubah role akun sendiri")
    if values.get("counter_id"):
        counter = await db.scalar(
            select(Counter).where(Counter.id == values["counter_id"], Counter.branch_id == scope.branch.id)
        )
        if not counter:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Counter tidak ditemukan")
    await ensure_branch_admin_remains(db, user, values)
    changed_fields = sorted(values)
    password = values.pop("password", None)
    if password:
        values["password_hash"] = hash_password(password)
    for key, value in values.items():
        setattr(user, key, value)
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="user.updated",
        entity_type="user",
        entity_id=user.id,
        summary=f"Akun {user.name} diperbarui",
        metadata={
            "changed_fields": changed_fields,
            "password_changed": bool(password),
            "name": user.name,
            "email": user.email,
            "role": user.role.value,
            "active": user.active,
        },
    )
    await db.commit()
    await db.refresh(user, ["branch"])
    return user


@router.delete("/staff/{user_id}", status_code=status.HTTP_204_NO_CONTENT)
async def delete_staff(
    user_id: uuid.UUID,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    if scope.user.role != UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akun cabang tidak dapat menghapus akun staf")
    user = await db.scalar(
        select(User).where(
            User.id == user_id,
            User.branch_id == scope.branch.id,
            User.role.in_([UserRole.ADMIN, UserRole.STAFF]),
        )
    )
    if not user:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Pengguna tidak ditemukan")
    if user.id == scope.user.id:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Tidak dapat menghapus akun sendiri")
    await ensure_branch_admin_remains(db, user, {"active": False})
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="user.deleted",
        entity_type="user",
        entity_id=user.id,
        summary=f"Akun {user.name} dihapus",
        metadata={"name": user.name, "email": user.email, "role": user.role.value},
    )
    await db.delete(user)
    await db.commit()


@router.get("/jobs", response_model=JobListResponse)
async def list_jobs(
    job_status: JobStatus | None = Query(default=None, alias="status"),
    limit: int = Query(default=200, ge=1, le=500),
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    query = select(Job).where(Job.branch_id == scope.branch.id)
    count_query = select(func.count()).select_from(Job).where(Job.branch_id == scope.branch.id)
    if job_status:
        query = query.where(Job.status == job_status)
        count_query = count_query.where(Job.status == job_status)
    total = int(await db.scalar(count_query) or 0)
    result = await db.execute(query.order_by(Job.created_at.desc()).limit(limit))
    return JobListResponse(items=result.scalars().all(), total=total)


@router.post("/jobs/{job_id}/retry", response_model=JobRead)
async def retry_job(
    job_id: uuid.UUID,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    job = await db.scalar(select(Job).where(Job.id == job_id, Job.branch_id == scope.branch.id))
    if not job:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Job tidak ditemukan")
    try:
        job = await retry_failed_job(db, job_id, commit=False)
        await record_activity(
            db,
            actor=scope.user,
            branch_id=scope.branch.id,
            action="job.retried",
            entity_type="job",
            entity_id=job.id,
            summary=f"Job {job.job_type} diulang",
            metadata={"job_type": job.job_type},
        )
        await db.commit()
        return job
    except LookupError as exc:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail=str(exc)) from exc
    except ValueError as exc:
        await db.rollback()
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=str(exc)) from exc


@router.get("/settings")
async def get_admin_settings(
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    values = await get_settings_map(db, branch_id=scope.branch.id)
    return [{"key": key, "value": value} for key, value in values.items()]


@router.put("/settings")
async def update_settings(
    payload: SettingsUpdate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    current = await get_settings_map(db, branch_id=scope.branch.id)
    updates = dict(payload.settings)
    if isinstance(updates.get("wa_templates"), dict) and isinstance(current.get("wa_templates"), dict):
        updates["wa_templates"] = {**current["wa_templates"], **updates["wa_templates"]}
    values = {**current, **updates}
    try:
        opening = time.fromisoformat(str(values["opening_time"]))
        closing = time.fromisoformat(str(values["closing_time"]))
    except ValueError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Format jam harus HH:MM") from exc
    if opening >= closing:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Jam tutup harus setelah jam buka")
    for key, minimum, maximum in (("reminder_threshold", 1, 20), ("qr_ttl_seconds", 30, 3600), ("session_ttl_seconds", 60, 3600), ("booking_slot_capacity", 1, 100)):
        if key not in updates:
            continue
        if isinstance(updates[key], bool):
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=f"Nilai {key} harus angka")
        try:
            numeric_value = int(updates[key])
        except (TypeError, ValueError) as exc:
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=f"Nilai {key} harus angka") from exc
        if not minimum <= numeric_value <= maximum:
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=f"Nilai {key} di luar rentang")
        updates[key] = numeric_value
    templates = updates.get("wa_templates")
    if "wa_templates" in updates and (
        not isinstance(templates, dict)
        or any(not isinstance(templates.get(key), str) for key in DEFAULT_SETTINGS["wa_templates"])
    ):
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Template WhatsApp tidak lengkap")
    for key in ("tv_video_enabled", "gold_prices_enabled"):
        if key in updates and not isinstance(updates[key], bool):
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=f"Nilai {key} harus benar atau salah")
    if "tv_video_url" in updates:
        updates["tv_video_url"] = await validate_video_url(updates["tv_video_url"], scope, db)
    if "tv_video_title" in updates:
        title = updates["tv_video_title"]
        if not isinstance(title, str) or len(title.strip()) > 120:
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Judul video maksimal 120 karakter")
        updates["tv_video_title"] = title.strip()
    video_url = updates.get("tv_video_url", current.get("tv_video_url", ""))
    if values["tv_video_enabled"] is True and not str(video_url).strip():
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="URL video wajib diisi jika video aktif")
    await set_settings(db, updates, branch_id=scope.branch.id)
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="settings.updated",
        entity_type="settings",
        entity_id=scope.branch.id,
        summary="Pengaturan cabang diperbarui",
        metadata={"changed_fields": sorted(updates)},
    )
    if set(updates) & {"tv_video_enabled", "tv_video_url", "tv_video_title", "gold_prices_enabled"}:
        await enqueue_realtime_event(
            db,
            f"display.{scope.branch.code}",
            "display.updated",
            {},
            branch_id=scope.branch.id,
        )
    await db.commit()
    return await get_admin_settings(scope, db)


@router.get("/tickets", response_model=TicketListResponse)
async def list_tickets(
    ticket_date: date | None = Query(default=None, alias="date"),
    ticket_status: TicketStatus | None = Query(default=None, alias="status"),
    service_id: uuid.UUID | None = None,
    search: str | None = Query(default=None, max_length=80),
    limit: int = Query(default=200, ge=1, le=500),
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    query = (
        select(Ticket)
        .where(Ticket.branch_id == scope.branch.id)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter).selectinload(Counter.service))
    )
    count_query = select(func.count()).select_from(Ticket).where(Ticket.branch_id == scope.branch.id)
    filters = []
    if ticket_date:
        filters.append(Ticket.ticket_date == ticket_date)
    if ticket_status:
        filters.append(Ticket.status == ticket_status)
    if service_id:
        service = await db.scalar(select(Service.id).where(Service.id == service_id, Service.branch_id == scope.branch.id))
        if not service:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Layanan tidak ditemukan")
        filters.append(Ticket.service_id == service_id)
    if search and search.strip():
        term = f"%{search.strip()}%"
        filters.append(or_(Ticket.ticket_code.ilike(term), Ticket.customer_name.ilike(term), Ticket.phone.ilike(term)))
    if filters:
        query = query.where(*filters)
        count_query = count_query.where(*filters)
    total = int(await db.scalar(count_query) or 0)
    result = await db.execute(query.order_by(Ticket.created_at.desc()).limit(limit))
    return TicketListResponse(items=result.scalars().all(), total=total)


@router.patch("/tickets/{ticket_id}/xrf", response_model=TicketAdminRead)
async def update_xrf(
    ticket_id: uuid.UUID,
    payload: XrfUpdate,
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    ticket = await db.scalar(select(Ticket).where(Ticket.id == ticket_id, Ticket.branch_id == scope.branch.id))
    if not ticket:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Tiket tidak ditemukan")
    values = payload.model_dump(exclude_unset=True)
    for key, value in values.items():
        setattr(ticket, key, value)
    await record_activity(
        db,
        actor=scope.user,
        branch_id=scope.branch.id,
        action="ticket.xrf_updated",
        entity_type="ticket",
        entity_id=ticket.id,
        summary=f"Hasil XRF tiket {ticket.ticket_code} diperbarui",
        metadata={"changed_fields": sorted(values)},
    )
    await db.commit()
    result = await db.execute(
        select(Ticket)
        .options(selectinload(Ticket.service), selectinload(Ticket.counter).selectinload(Counter.service))
        .where(Ticket.id == ticket_id, Ticket.branch_id == scope.branch.id)
    )
    return result.scalar_one()
