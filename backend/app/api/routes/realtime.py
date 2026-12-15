import asyncio
import uuid
from datetime import UTC, datetime, timedelta

import jwt
from fastapi import APIRouter, Depends, HTTPException, WebSocket, WebSocketDisconnect, status
from sqlalchemy import inspect
from sqlalchemy.ext.asyncio import AsyncSession

from ...config import get_settings
from ...database import SessionLocal, get_db
from ...models import Branch, Counter, User, UserRole
from ...schemas import WebSocketTicketRequest, WebSocketTicketResponse
from ...security import build_monitor_cs_user, get_counter_user
from ...services.rate_limit import check_rate_limit, client_ip
from ...services.realtime import hub

router = APIRouter(tags=["Realtime"])


def can_access_counter(user: User, channel: str) -> bool:
    if not channel.startswith("counter."):
        return False
    return user.role == UserRole.ADMIN or (user.role == UserRole.STAFF and channel == f"counter.{user.counter_id}")


async def counter_belongs_to_user(db: AsyncSession, user: User, channel: str) -> bool:
    if not user.branch_id:
        return False
    branch = await db.get(Branch, user.branch_id)
    if not branch or not branch.active:
        return False
    try:
        counter_id = uuid.UUID(channel.removeprefix("counter."))
    except ValueError:
        return False
    counter = await db.get(Counter, counter_id)
    return bool(counter and counter.active and counter.branch_id == user.branch_id)


async def counter_user_for_channel(channel: str, token: str | None) -> User | None:
    if not channel.startswith("counter.") or not token:
        return None
    try:
        payload = jwt.decode(token, get_settings().jwt_secret, algorithms=["HS256"])
        if payload.get("purpose") != "websocket" or payload.get("channel") != channel:
            return None
        user_id = uuid.UUID(payload["sub"])
    except (jwt.PyJWTError, KeyError, ValueError):
        return None
    if payload.get("source") == "monitor_cs":
        user = build_monitor_cs_user(payload)
        if not user:
            return None
        async with SessionLocal() as db:
            if can_access_counter(user, channel) and await counter_belongs_to_user(db, user, channel):
                return user
        return None
    async with SessionLocal() as db:
        user = await db.get(User, user_id)
        if not user or not user.active or user.login_blocked:
            return None
        if can_access_counter(user, channel) and await counter_belongs_to_user(db, user, channel):
            return user
    return None


async def counter_user_is_authorized(counter_user: User | uuid.UUID, channel: str) -> bool:
    async with SessionLocal() as db:
        if not isinstance(counter_user, uuid.UUID) and inspect(counter_user).transient:
            return bool(
                can_access_counter(counter_user, channel)
                and await counter_belongs_to_user(db, counter_user, channel)
            )
        user_id = counter_user if isinstance(counter_user, uuid.UUID) else counter_user.id
        user = await db.get(User, user_id)
        return bool(
            user
            and user.active
            and not user.login_blocked
            and can_access_counter(user, channel)
            and await counter_belongs_to_user(db, user, channel)
        )


@router.post("/api/realtime/ticket", response_model=WebSocketTicketResponse)
async def create_websocket_ticket(
    payload: WebSocketTicketRequest,
    user: User = Depends(get_counter_user),
    db: AsyncSession = Depends(get_db),
):
    if not can_access_counter(user, payload.channel) or not await counter_belongs_to_user(db, user, payload.channel):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses kanal ditolak")
    now = datetime.now(UTC)
    expires_in = 30
    claims: dict[str, object] = {
        "sub": str(user.id),
        "purpose": "websocket",
        "channel": payload.channel,
        "jti": uuid.uuid4().hex,
        "iat": now,
        "exp": now + timedelta(seconds=expires_in),
    }
    if inspect(user).transient:
        claims.update(
            {
                "source": "monitor_cs",
                "role": user.role.value,
                "branch_id": str(user.branch_id) if user.branch_id else None,
                "counter_id": str(user.counter_id) if user.counter_id else None,
                "name": user.name,
                "email": user.email,
            }
        )
    ticket = jwt.encode(
        claims,
        get_settings().jwt_secret,
        algorithm="HS256",
    )
    return WebSocketTicketResponse(ticket=ticket, expires_in=expires_in)


async def authorize_channel(channel: str, token: str | None) -> bool:
    if channel.startswith("display.") and len(channel.split(".")) == 2:
        return True
    if channel.startswith("queue.") and len(channel.split(".")) == 3:
        return True
    if channel.startswith("kiosk.") and len(channel.split(".")) == 3:
        return True
    if channel.startswith("ticket.") and len(channel.split(".")) == 2:
        return True
    return await counter_user_for_channel(channel, token) is not None


@router.websocket("/ws/{channel}")
async def websocket_channel(channel: str, websocket: WebSocket, token: str | None = None):
    allowed, _ = await check_rate_limit("websocket", client_ip(websocket), 60, 60)
    if not allowed:
        await websocket.close(code=status.WS_1013_TRY_AGAIN_LATER)
        return
    counter_user = await counter_user_for_channel(channel, token) if channel.startswith("counter.") else None
    if len(channel) > 180 or (channel.startswith("counter.") and not counter_user):
        await websocket.close(code=status.WS_1008_POLICY_VIOLATION)
        return
    if not channel.startswith("counter.") and not await authorize_channel(channel, token):
        await websocket.close(code=status.WS_1008_POLICY_VIOLATION)
        return
    await hub.manager.connect(channel, websocket)
    await websocket.send_json({"event": "connected", "data": {"channel": channel}})
    try:
        while True:
            try:
                message = await asyncio.wait_for(websocket.receive_text(), timeout=15)
            except TimeoutError:
                if counter_user and not await counter_user_is_authorized(counter_user, channel):
                    await websocket.close(code=status.WS_1008_POLICY_VIOLATION)
                    return
                await websocket.send_json({"event": "pong"})
                continue
            if message == "ping":
                await websocket.send_json({"event": "pong"})
    except WebSocketDisconnect:
        pass
    finally:
        await hub.manager.disconnect(channel, websocket)
