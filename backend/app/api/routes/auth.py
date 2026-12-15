import math
import re
import uuid
from datetime import timedelta

from fastapi import APIRouter, Depends, HTTPException, Request, Response, status
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from ...database import get_db
from ...models import Branch, User, UserRole
from ...schemas import ChangePasswordRequest, LoginRequest, StaffLoginRequest, TokenResponse, UserRead
from ...security import create_access_token, get_current_user, hash_password, verify_password
from ...services.activity_service import record_activity
from ...services.branch_service import ensure_standard_services
from ...services.gold_price_service import infer_branch_gold_regions
from ...services.monitor_cs import (
    _BRANCH_CODE_ALIASES,
    MonitorCsVerifyError,
    find_monitor_cs_counter_for_staff,
    verify_monitor_cs_staff,
)
from ...services.rate_limit import (
    client_ip,
    enforce_rate_limit,
    request_identity,
)
from ...state_machine import ensure_aware, utcnow

router = APIRouter(prefix="/auth", tags=["Authentication"])
FIRST_LOGIN_COOLDOWN_ATTEMPT = 5
SECOND_LOGIN_COOLDOWN_ATTEMPT = 8
PERMANENT_LOGIN_BLOCK_ATTEMPT = 9
MAX_PASSWORD_CHANGES = 3


async def _enforce_login_rate_limit(category: str, identifier: str, limit: int, window_seconds: int) -> dict[str, str]:
    try:
        return await enforce_rate_limit(category, identifier, limit, window_seconds)
    except HTTPException as exc:
        retry_after = max(1, int((exc.headers or {}).get("Retry-After", window_seconds)))
        wait_minutes = max(1, math.ceil(retry_after / 60))
        raise HTTPException(
            status_code=status.HTTP_429_TOO_MANY_REQUESTS,
            detail=f"Terlalu banyak percobaan login. Tunggu {wait_minutes} menit sebelum mencoba lagi.",
            headers=exc.headers,
        ) from exc


@router.post("/login", response_model=TokenResponse)
async def login(payload: LoginRequest, request: Request, response: Response, db: AsyncSession = Depends(get_db)):
    email = payload.email.lower()
    ip_headers = await _enforce_login_rate_limit("login-ip", client_ip(request), 300, 300)
    rl_headers = await _enforce_login_rate_limit("login", request_identity(request, email), 10, 300)
    merged_headers = {**ip_headers, **rl_headers}
    for header_key, header_val in merged_headers.items():
        response.headers[header_key] = header_val
    result = await db.execute(select(User).where(User.email == email).with_for_update())
    user = result.scalar_one_or_none()
    if not user:
        remaining = min(
            int(ip_headers.get("X-RateLimit-Remaining", "0")),
            int(rl_headers.get("X-RateLimit-Remaining", "0")),
        )
        detail = (
            f"Email atau password salah. Sisa {remaining} kali percobaan sebelum jeda 5 menit."
            if remaining > 0
            else "Email atau password salah."
        )
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=detail, headers=merged_headers)
    if user.login_blocked:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Akun diblokir setelah terlalu banyak percobaan login. Hubungi Super Admin untuk membuka blokir.",
            headers=merged_headers,
        )
    if not user.active:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Akun Anda tidak aktif atau diblokir. Hubungi Admin IT untuk membuka blokir.",
            headers=merged_headers,
        )
    now = utcnow()
    if user.login_locked_until:
        locked_until = ensure_aware(user.login_locked_until)
        if now < locked_until:
            retry_after = max(1, math.ceil((locked_until - now).total_seconds()))
            wait_minutes = max(1, math.ceil(retry_after / 60))
            raise HTTPException(
                status_code=status.HTTP_429_TOO_MANY_REQUESTS,
                detail=f"Terlalu banyak percobaan login. Tunggu {wait_minutes} menit lagi sebelum mencoba kembali.",
                headers={**merged_headers, "Retry-After": str(retry_after)},
            )
        user.login_locked_until = None
    if not verify_password(user.password_hash, payload.password):
        user.login_failed_attempts += 1
        failures = user.login_failed_attempts
        cooldown = None
        if failures == FIRST_LOGIN_COOLDOWN_ATTEMPT:
            cooldown = timedelta(minutes=5)
        elif failures == SECOND_LOGIN_COOLDOWN_ATTEMPT:
            cooldown = timedelta(minutes=10)
        elif failures >= PERMANENT_LOGIN_BLOCK_ATTEMPT:
            user.login_blocked = True
            await record_activity(
                db,
                actor=None,
                actor_name="Sistem",
                branch_id=user.branch_id,
                action="auth.account_blocked",
                entity_type="user",
                entity_id=user.id,
                summary=f"Akun {user.email} diblokir setelah terlalu banyak percobaan login",
                metadata={"failed_attempts": failures},
            )
        if cooldown:
            user.login_locked_until = now + cooldown
        await db.commit()
        if user.login_blocked:
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Akun diblokir setelah terlalu banyak percobaan login. Hubungi Super Admin untuk membuka blokir.",
                headers=merged_headers,
            )
        if cooldown:
            raise HTTPException(
                status_code=status.HTTP_429_TOO_MANY_REQUESTS,
                detail=f"Terlalu banyak percobaan login. Tunggu {int(cooldown.total_seconds()) // 60} menit sebelum mencoba lagi.",
                headers={**merged_headers, "Retry-After": str(int(cooldown.total_seconds()))},
            )
        if failures < FIRST_LOGIN_COOLDOWN_ATTEMPT:
            remaining = FIRST_LOGIN_COOLDOWN_ATTEMPT - failures
            detail = f"Email atau password salah. Sisa {remaining} kali percobaan sebelum jeda 5 menit."
        else:
            remaining = SECOND_LOGIN_COOLDOWN_ATTEMPT - failures
            detail = f"Email atau password salah. Sisa {remaining} kali percobaan sebelum jeda 10 menit."
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=detail, headers=merged_headers)

    user.login_failed_attempts = 0
    user.login_locked_until = None
    await record_activity(
        db,
        actor=user,
        branch_id=user.branch_id,
        action="auth.login",
        entity_type="auth",
        entity_id=user.id,
        summary=f"{user.name} berhasil masuk",
    )
    await db.commit()
    return TokenResponse(access_token=create_access_token(user), user=UserRead.model_validate(user))


def _map_monitor_cs_role(ext_role: str) -> UserRole:
    normalized = ext_role.strip().lower()
    if normalized == "superadmin":
        return UserRole.SUPERADMIN
    if normalized in {"admin", "headstore", "checker", "finance"}:
        return UserRole.ADMIN
    return UserRole.STAFF


async def _resolve_monitor_cs_branch(
    db: AsyncSession,
    *,
    ext_branch: dict | None,
    requested_branch: str | None,
) -> Branch | None:
    candidates: list[str] = []
    if isinstance(ext_branch, dict) and ext_branch.get("code"):
        ext_code = str(ext_branch["code"]).strip().upper()
        candidates.append(ext_code)
        for alias in _BRANCH_CODE_ALIASES.get(ext_code, ()):
            candidates.append(alias.upper())
    if requested_branch and requested_branch.strip():
        candidates.append(requested_branch.strip().upper())

    for code in candidates:
        found = await db.scalar(select(Branch).where(Branch.code == code))
        if found:
            return found

    if isinstance(ext_branch, dict) and ext_branch.get("code"):
        ext_code = str(ext_branch["code"]).strip().upper()[:24]
        ext_name = str(ext_branch.get("name") or ext_code).strip()[:120]
        karat_region, buyback_region = infer_branch_gold_regions(ext_code, ext_name)
        branch = Branch(
            code=ext_code,
            name=ext_name,
            gold_karat_region=karat_region,
            gold_buyback_region=buyback_region,
            active=True,
        )
        db.add(branch)
        await db.flush()
        await ensure_standard_services(db, branch.id)
        return branch
    return None


@router.post("/staff-login", response_model=TokenResponse)
async def staff_login(
    payload: StaffLoginRequest,
    request: Request,
    response: Response,
    db: AsyncSession = Depends(get_db),
):
    ip_headers = await _enforce_login_rate_limit("login-ip", client_ip(request), 300, 300)
    for header_key, header_val in ip_headers.items():
        response.headers[header_key] = header_val

    try:
        verified = await verify_monitor_cs_staff(
            username=payload.username,
            pin=payload.pin,
            branch_code=payload.branch,
        )
    except MonitorCsVerifyError as exc:
        raise HTTPException(
            status_code=exc.status_code,
            detail=exc.detail,
            headers={**ip_headers, **exc.headers},
        ) from exc

    staff = verified["staff"]
    ext_branch = verified.get("branch") if isinstance(verified.get("branch"), dict) else None
    staff_id = str(staff.get("id") or "").strip()
    staff_name = str(staff.get("name") or staff.get("username") or "Petugas CS").strip()[:120]
    raw_username = str(staff.get("username") or payload.username).strip().lower()
    role = _map_monitor_cs_role(str(staff.get("role") or "cs"))

    try:
        user_uuid = uuid.UUID(staff_id) if staff_id else uuid.uuid5(uuid.NAMESPACE_DNS, f"monitor-cs:{raw_username}")
    except ValueError:
        user_uuid = uuid.uuid5(uuid.NAMESPACE_DNS, f"monitor-cs:{staff_id or raw_username}")

    branch = None
    if role != UserRole.SUPERADMIN:
        branch = await _resolve_monitor_cs_branch(
            db,
            ext_branch=ext_branch,
            requested_branch=payload.branch,
        )
        if not branch:
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Cabang petugas tidak ditemukan di sistem antrian.",
                headers=ip_headers,
            )
        if not branch.active:
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Cabang petugas sedang nonaktif.",
                headers=ip_headers,
            )

    if role == UserRole.ADMIN and branch and staff_name.upper().startswith(("HEAD STORE", "ADMIN ")):
        from ...services.staff_directory import (
            StaffDirectoryError,
            branch_label_matches,
            get_staff_directory_entries,
        )

        try:
            _, _, emp_rows = await get_staff_directory_entries(max_age_minutes=30)
        except StaffDirectoryError:
            emp_rows = []
        head_matches = [
            row.name
            for row in emp_rows
            if branch_label_matches(branch.name, row.branch_label) and "head store" in (row.position or "").lower()
        ]
        if len(head_matches) == 1:
            staff_name = head_matches[0][:120]

    safe_username = re.sub(r"[^a-z0-9._+-]", ".", raw_username).strip(".") or f"mcs-{user_uuid}"
    synthetic_email = raw_username if "@" in raw_username else f"{safe_username}@monitor-cs.local"
    now = utcnow()
    resolved_counter_id: uuid.UUID | None = None
    if role == UserRole.STAFF:
        resolved_counter_id = await find_monitor_cs_counter_for_staff(
            db,
            staff_id=staff_id,
            branch_id=branch.id if branch else None,
        )

    # Stateless Monitor-CS user: never persisted to the local `users` table.
    user = User(
        id=user_uuid,
        branch_id=branch.id if branch else None,
        counter_id=resolved_counter_id,
        name=staff_name,
        email=synthetic_email,
        password_hash="",
        role=role,
        active=True,
        login_blocked=False,
        login_failed_attempts=0,
        password_change_count=0,
        created_at=now,
        updated_at=now,
    )
    from sqlalchemy.orm import make_transient

    make_transient(user)
    user.branch = branch

    await record_activity(
        db,
        actor=user,
        branch_id=user.branch_id,
        action="auth.staff_login",
        entity_type="auth",
        entity_id=user.id,
        summary=f"{user.name} masuk via Monitor-CS",
        metadata={"role": str(staff.get("role") or "cs"), "demo": bool(staff.get("demo", False))},
    )
    await db.commit()
    return TokenResponse(
        access_token=create_access_token(user, source="monitor_cs"),
        user=UserRead.model_validate(user),
    )


@router.get("/me", response_model=UserRead)
async def me(user: User = Depends(get_current_user)):
    return user


@router.post("/change-password", response_model=UserRead)
async def change_password(
    payload: ChangePasswordRequest,
    user: User = Depends(get_current_user),
    db: AsyncSession = Depends(get_db),
):
    if not user.password_hash:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Ubah PIN petugas dilakukan di sistem Monitor-CS.",
        )
    if user.password_change_count >= MAX_PASSWORD_CHANGES:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Batas maksimal 3 kali ubah password sudah tercapai. Hubungi Admin IT untuk mengubah password.",
        )
    if not verify_password(user.password_hash, payload.current_password):
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="Password saat ini salah.",
        )
    if payload.current_password == payload.new_password:
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="Password baru harus berbeda dari password saat ini.",
        )
    user.password_hash = hash_password(payload.new_password)
    user.password_change_count += 1
    await record_activity(
        db,
        actor=user,
        branch_id=user.branch_id,
        action="auth.password_changed",
        entity_type="auth",
        entity_id=user.id,
        summary=f"{user.name} mengubah password ({user.password_change_count}/{MAX_PASSWORD_CHANGES})",
    )
    await db.commit()
    await db.refresh(user)
    return user
