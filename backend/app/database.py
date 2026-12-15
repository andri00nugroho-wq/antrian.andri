import asyncio
from collections.abc import AsyncGenerator
from urllib.parse import parse_qs, urlencode, urlsplit, urlunsplit

from sqlalchemy import event
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine
from sqlalchemy.orm import DeclarativeBase, Session

from .config import get_settings


def _prepare_async_db_config(raw_url: str) -> tuple[str, dict]:
    """Strip libpq ssl/sslmode query params for asyncpg and configure pooler-safe connect_args."""
    if raw_url.startswith("sqlite"):
        return raw_url, {"check_same_thread": False}

    parts = urlsplit(raw_url)
    query = parse_qs(parts.query, keep_blank_values=True)
    connect_args: dict = {}

    ssl_vals = query.pop("sslmode", None) or query.pop("ssl", None)
    if ssl_vals and ssl_vals[0]:
        mode = ssl_vals[0].lower()
        if mode in {"disable", "false", "0"}:
            connect_args["ssl"] = False
        else:
            connect_args["ssl"] = ssl_vals[0]

    if parts.hostname and "-pooler" in parts.hostname:
        connect_args["statement_cache_size"] = 0

    clean_query = urlencode(query, doseq=True)
    clean_url = urlunsplit((parts.scheme, parts.netloc, parts.path, clean_query, parts.fragment))
    return clean_url, connect_args


settings = get_settings()
_db_url, _connect_args = _prepare_async_db_config(settings.database_url)
engine_kwargs: dict = {"pool_pre_ping": True}
if settings.database_url.startswith("sqlite"):
    engine_kwargs["connect_args"] = _connect_args
else:
    # Bound per-process pools so API and background workers stay below the PostgreSQL cap.
    engine_kwargs.update(pool_size=2, max_overflow=2, pool_recycle=1800)
    if _connect_args:
        engine_kwargs["connect_args"] = _connect_args

engine = create_async_engine(_db_url, **engine_kwargs)
SessionLocal = async_sessionmaker(engine, class_=AsyncSession, expire_on_commit=False)


class Base(DeclarativeBase):
    pass


async def _publish_realtime_events(events: list[tuple[str, str, dict]]) -> None:
    from .services.realtime import hub

    for channel, event_name, data in events:
        try:
            await hub.publish(channel, event_name, data)
        except Exception:
            pass


@event.listens_for(Session, "after_commit")
def _after_commit_publish_realtime(session: Session) -> None:
    events = session.info.pop("_realtime_events", None)
    if not events:
        return
    try:
        loop = asyncio.get_running_loop()
    except RuntimeError:
        return
    loop.create_task(_publish_realtime_events(events))


@event.listens_for(Session, "after_rollback")
def _after_rollback_clear_realtime(session: Session) -> None:
    session.info.pop("_realtime_events", None)


async def get_db() -> AsyncGenerator[AsyncSession, None]:
    async with SessionLocal() as session:
        try:
            yield session
        except Exception:
            await session.rollback()
            raise
