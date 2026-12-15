import asyncio
import json
import logging
import time
import uuid
from contextlib import asynccontextmanager

from fastapi import FastAPI, HTTPException, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse, Response
from sqlalchemy import select, text
from sqlalchemy.exc import IntegrityError

from .api.routes import (
    admin,
    auth,
    counters,
    display,
    kiosk,
    media,
    prices,
    public,
    realtime,
    reports,
    superadmin,
    tickets,
    webhooks,
)
from .config import get_settings
from .database import SessionLocal
from .models import User, UserRole
from .schemas import HealthRead
from .services.branch_service import ensure_default_branch, ensure_standard_counters, ensure_standard_services
from .services.rate_limit import enforce_rate_limit, policy_for, request_device_identity
from .services.realtime import hub
from .services.settings_service import ensure_defaults

logger = logging.getLogger(__name__)


class RequestBodyLimitMiddleware:
    def __init__(self, app, max_bytes: int) -> None:
        self.app = app
        self.max_bytes = max_bytes

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] != "http" or scope["method"] not in {"POST", "PUT", "PATCH"}:
            await self.app(scope, receive, send)
            return
        if scope.get("path") in {"/api/admin/media", "/api/superadmin/media"}:
            await self.app(scope, receive, send)
            return
        chunks: list[bytes] = []
        total = 0
        while True:
            message = await receive()
            if message["type"] == "http.disconnect":
                await JSONResponse(status_code=400, content={"detail": "Koneksi terputus sebelum body terbaca"})(scope, receive, send)
                return
            body = message.get("body", b"")
            total += len(body)
            if total > self.max_bytes:
                await JSONResponse(status_code=413, content={"detail": "Ukuran request terlalu besar"})(scope, receive, send)
                return
            chunks.append(body)
            if not message.get("more_body", False):
                break
        body = b"".join(chunks)
        delivered = False

        async def replay_receive():
            nonlocal delivered
            if not delivered:
                delivered = True
                return {"type": "http.request", "body": body, "more_body": False}
            return {"type": "http.disconnect"}

        await self.app(scope, replay_receive, send)


@asynccontextmanager
async def lifespan(_app: FastAPI):
    async with SessionLocal() as db:
        branch = await ensure_default_branch(db)
        await ensure_standard_services(db, branch.id)
        await ensure_standard_counters(db, branch.id)
        await ensure_defaults(db)
        from .models import Branch
        active_branches = (await db.execute(select(Branch).where(Branch.active))).scalars().all()
        for active_branch in active_branches:
            await ensure_standard_services(db, active_branch.id)
            await ensure_standard_counters(db, active_branch.id)
        admin_exists = await db.scalar(
            select(User.id).where(User.role.in_((UserRole.ADMIN, UserRole.SUPERADMIN)), User.active).limit(1)
        )
        if not admin_exists:
            raise RuntimeError("Administrator aktif belum dikonfigurasi. Isi ADMIN_EMAIL dan ADMIN_PASSWORD.")
        await db.commit()
    await hub.startup()
    yield
    await hub.shutdown()


settings = get_settings()
_is_prod = settings.environment == "production"
app = FastAPI(
    title=settings.app_name,
    version="1.0.0",
    lifespan=lifespan,
    docs_url=None if _is_prod else "/docs",
    redoc_url=None if _is_prod else "/redoc",
    openapi_url=None if _is_prod else "/openapi.json",
)
app.add_middleware(
    CORSMiddleware,
    allow_origins=settings.cors_origin_list,
    allow_credentials=True,
    allow_methods=["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"],
    allow_headers=["Authorization", "Content-Type", "X-API-Key"],
)
app.add_middleware(RequestBodyLimitMiddleware, max_bytes=1_048_576)


@app.middleware("http")
async def request_guards(request: Request, call_next):
    if request.method in {"POST", "PUT", "PATCH"}:
        try:
            content_length = int(request.headers.get("content-length", "0"))
        except ValueError:
            content_length = 0
        if request.url.path not in {"/api/admin/media", "/api/superadmin/media"} and content_length > 1_048_576:
            return JSONResponse(status_code=413, content={"detail": "Ukuran request terlalu besar"})
    policy = policy_for(request.method, request.url.path)
    rl_headers: dict[str, str] = {}
    if policy:
        try:
            rl_headers = await enforce_rate_limit(
                policy.category,
                request_device_identity(request, policy.category),
                policy.limit,
                policy.window_seconds,
            )
        except HTTPException as exc:
            return JSONResponse(
                status_code=exc.status_code,
                content={"detail": exc.detail},
                headers=exc.headers,
            )
    response = await call_next(request)
    for k, v in rl_headers.items():
        response.headers.setdefault(k, v)
    return response


@app.middleware("http")
async def security_headers(request: Request, call_next):
    request_id = request.headers.get("X-Request-Id") or str(uuid.uuid4())
    started_at = time.monotonic()
    response = await call_next(request)
    elapsed_ms = (time.monotonic() - started_at) * 1000
    response.headers["X-Request-Id"] = request_id
    response.headers["X-Process-Time-Ms"] = f"{elapsed_ms:.1f}"
    if elapsed_ms >= 500:
        logger.warning(
            "Slow HTTP request: method=%s path=%s status=%d duration_ms=%.1f request_id=%s",
            request.method,
            request.url.path,
            response.status_code,
            elapsed_ms,
            request_id,
        )
    response.headers["X-Content-Type-Options"] = "nosniff"
    response.headers["X-Frame-Options"] = "SAMEORIGIN"
    response.headers["Referrer-Policy"] = "strict-origin-when-cross-origin"
    response.headers["Permissions-Policy"] = "camera=(), microphone=(), geolocation=()"
    if request.url.path.startswith(("/api/auth/", "/api/admin/", "/api/superadmin/", "/api/external/")):
        response.headers["Cache-Control"] = "no-store"
    return response


@app.exception_handler(IntegrityError)
async def integrity_error_handler(_request: Request, _exc: IntegrityError):
    return JSONResponse(status_code=409, content={"detail": "Data sudah digunakan atau melanggar aturan unik"})


_health_cache_expires = 0.0
_health_cache_redis_id: int | None = None
_health_cache_bytes: bytes | None = None


@app.get("/api/health", response_model=HealthRead)
async def health():
    global _health_cache_expires, _health_cache_redis_id, _health_cache_bytes
    now_mono = time.monotonic()
    redis_id = id(hub.redis) if hub.redis is not None else None
    if (
        _health_cache_bytes is not None
        and now_mono < _health_cache_expires
        and redis_id is not None
        and redis_id == _health_cache_redis_id
    ):
        return Response(content=_health_cache_bytes, status_code=200, media_type="application/json")

    try:
        async with SessionLocal() as db:
            await db.execute(text("SELECT 1"))
        database = "ok"
    except Exception:
        database = "error"
    try:
        if not hub.redis:
            raise RuntimeError("Redis belum terhubung")
        await asyncio.wait_for(hub.redis.ping(), timeout=1.5)
        redis = "ok"
    except Exception:
        redis = "unavailable"
    healthy = database == "ok" and redis == "ok"
    payload = HealthRead(
        status="ok" if healthy else "degraded",
        app=settings.app_name,
        version="1.0.0",
        database=database,
        redis=redis,
    ).model_dump(mode="json")
    if healthy:
        body = json.dumps(payload, separators=(",", ":")).encode("utf-8")
        _health_cache_bytes = body
        _health_cache_redis_id = redis_id
        _health_cache_expires = now_mono + 1.0
        return Response(content=body, status_code=200, media_type="application/json")
    _health_cache_bytes = None
    _health_cache_expires = 0.0
    return JSONResponse(status_code=503, content=payload)


app.include_router(auth.router, prefix="/api")
app.include_router(kiosk.router, prefix="/api")
app.include_router(media.router, prefix="/api")
app.include_router(tickets.router, prefix="/api")
app.include_router(counters.router, prefix="/api")
app.include_router(display.router, prefix="/api")
app.include_router(prices.router, prefix="/api")
app.include_router(public.router, prefix="/api")
app.include_router(admin.router, prefix="/api")
app.include_router(superadmin.router, prefix="/api")
app.include_router(superadmin.external_router, prefix="/api")
app.include_router(reports.router, prefix="/api")
app.include_router(webhooks.router, prefix="/api")
app.include_router(realtime.router)
