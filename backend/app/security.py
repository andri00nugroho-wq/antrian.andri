import uuid
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from typing import Any

import jwt
from argon2 import PasswordHasher
from argon2.exceptions import InvalidHashError, VerificationError
from fastapi import Depends, HTTPException, Query, status
from fastapi.security import OAuth2PasswordBearer
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import make_transient, selectinload

from .config import get_settings
from .database import get_db
from .models import Branch, Counter, User, UserRole
from .services.branch_service import DEFAULT_BRANCH_CODE, get_branch, get_branch_by_id

password_hasher = PasswordHasher()
oauth2_scheme = OAuth2PasswordBearer(tokenUrl="/api/auth/login", auto_error=False)


def hash_password(password: str) -> str:
    return password_hasher.hash(password)


def verify_password(password_hash: str, password: str) -> bool:
    try:
        return password_hasher.verify(password_hash, password)
    except (VerificationError, InvalidHashError):
        return False


def create_access_token(user: User, *, source: str = "local") -> str:
    settings = get_settings()
    now = datetime.now(UTC)
    payload: dict[str, Any] = {
        "sub": str(user.id),
        "role": user.role.value,
        "branch_id": str(user.branch_id) if user.branch_id else None,
        "iat": now,
        "exp": now + timedelta(minutes=settings.access_token_minutes),
    }
    if source == "monitor_cs":
        payload["source"] = "monitor_cs"
        payload["name"] = user.name
        payload["email"] = user.email
        payload["counter_id"] = str(user.counter_id) if user.counter_id else None
    return jwt.encode(payload, settings.jwt_secret, algorithm="HS256")


def build_monitor_cs_user(payload: dict[str, Any], *, branch: Branch | None = None) -> User | None:
    """Reconstruct a transient User from Monitor-CS JWT claims without DB persistence."""
    try:
        user_id = uuid.UUID(payload["sub"])
        role = UserRole(str(payload["role"]))
        branch_id = uuid.UUID(payload["branch_id"]) if payload.get("branch_id") else None
        counter_id = uuid.UUID(payload["counter_id"]) if payload.get("counter_id") else None
    except (KeyError, ValueError):
        return None
    if role == UserRole.SUPERADMIN:
        return None
    now = datetime.now(UTC)
    user = User(
        id=user_id,
        branch_id=branch_id,
        counter_id=counter_id,
        name=str(payload.get("name") or "Petugas CS")[:120],
        email=str(payload.get("email") or f"mcs-{user_id}@monitor-cs.local")[:255],
        password_hash="",
        role=role,
        active=True,
        login_blocked=False,
        login_failed_attempts=0,
        password_change_count=0,
        created_at=now,
        updated_at=now,
    )
    make_transient(user)
    user.branch = branch
    return user


async def get_current_user(
    token: str | None = Depends(oauth2_scheme),
    db: AsyncSession = Depends(get_db),
) -> User:
    unauthorized = HTTPException(
        status_code=status.HTTP_401_UNAUTHORIZED,
        detail="Sesi tidak valid atau telah berakhir",
        headers={"WWW-Authenticate": "Bearer"},
    )
    if not token:
        raise unauthorized
    try:
        payload = jwt.decode(token, get_settings().jwt_secret, algorithms=["HS256"])
        user_id = uuid.UUID(payload["sub"])
    except (jwt.PyJWTError, KeyError, ValueError):
        raise unauthorized from None
    if payload.get("source") == "monitor_cs":
        branch_id_raw = payload.get("branch_id")
        try:
            branch_id = uuid.UUID(branch_id_raw) if branch_id_raw else None
        except ValueError:
            raise unauthorized from None
        branch = await db.get(Branch, branch_id) if branch_id else None
        user = build_monitor_cs_user(payload, branch=branch)
        if not user:
            raise unauthorized
        return user
    result = await db.execute(select(User).options(selectinload(User.branch)).where(User.id == user_id))
    user = result.scalar_one_or_none()
    if not user or not user.active or user.login_blocked:
        raise unauthorized
    return user


async def require_admin(user: User = Depends(get_current_user)) -> User:
    if user.role == UserRole.SUPERADMIN:
        return user
    if user.role == UserRole.ADMIN and user.branch_id:
        return user
    raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses khusus admin cabang")


async def require_superadmin(user: User = Depends(get_current_user)) -> User:
    if user.role != UserRole.SUPERADMIN:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses khusus SUPERADMIN")
    return user


@dataclass(frozen=True)
class BranchScope:
    user: User
    branch: Branch


async def get_branch_scope(
    branch_code: str | None = Query(default=None, alias="branch"),
    branch_id: uuid.UUID | None = Query(default=None),
    user: User = Depends(require_admin),
    db: AsyncSession = Depends(get_db),
) -> BranchScope:
    if user.role == UserRole.SUPERADMIN:
        branch = (
            await get_branch_by_id(db, branch_id)
            if branch_id
            else await get_branch(db, branch_code or DEFAULT_BRANCH_CODE)
        )
        if branch_code and branch.code != branch_code.strip().upper():
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Parameter branch dan branch_id menunjuk cabang berbeda",
            )
    else:
        if not user.branch_id:
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Admin belum ditugaskan ke cabang")
        branch = await get_branch_by_id(db, user.branch_id)
        if branch_id and branch_id != user.branch_id:
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses cabang lain ditolak")
        if branch_code and branch_code.strip().upper() != branch.code:
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses cabang lain ditolak")
    if not branch.active:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Cabang nonaktif")
    return BranchScope(user=user, branch=branch)


async def get_counter_user(
    user: User = Depends(get_current_user),
    db: AsyncSession = Depends(get_db),
) -> User:
    if not user.branch_id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Pengguna belum ditugaskan ke cabang")
    branch = await db.get(Branch, user.branch_id)
    if not branch or not branch.active:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Cabang pengguna nonaktif")
    if user.role == UserRole.ADMIN:
        return user
    if user.role == UserRole.STAFF and user.counter_id:
        counter = await db.scalar(
            select(Counter).where(
                Counter.id == user.counter_id,
                Counter.branch_id == user.branch_id,
                Counter.active,
            )
        )
        if counter:
            return user
    raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Pengguna belum ditugaskan ke counter aktif")


async def resolve_user_branch(db: AsyncSession, user: User, requested_branch: str | None) -> Branch:
    from .services.branch_service import get_branch

    if user.role == UserRole.SUPERADMIN:
        return await get_branch(db, requested_branch, active_only=True)
    if not user.branch_id:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Pengguna belum ditugaskan ke cabang")
    branch = await db.get(Branch, user.branch_id)
    if not branch or not branch.active:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Cabang pengguna nonaktif")
    if requested_branch and requested_branch.strip().upper() != branch.code.upper():
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail=f"Akses ditolak: akun Anda hanya dapat mengakses cabang {branch.code}",
        )
    return branch
