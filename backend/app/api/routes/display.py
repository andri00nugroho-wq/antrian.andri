import asyncio
from functools import lru_cache
from io import BytesIO

from fastapi import APIRouter, Depends, HTTPException, Query, Response, status
from redis.exceptions import RedisError
from sqlalchemy.ext.asyncio import AsyncSession

from ...database import get_db
from ...models import User
from ...schemas import DisplayRead, TvVideoPlaybackLeaseRead, TvVideoPlaybackLeaseRequest
from ...security import get_current_user, resolve_user_branch
from ...services.lm_rei_prices import get_lm_rei_chart_history, get_lm_rei_prices
from ...services.queue_service import get_display_payload
from ...services.realtime import hub
from ...services.video_playback import update_video_playback_lease

router = APIRouter(prefix="/display", tags=["Display"])


@lru_cache(maxsize=256)
def _synthesize_tts_mp3(text: str) -> bytes:
    from gtts import gTTS

    buf = BytesIO()
    tts = gTTS(text=text, lang="id", slow=False)
    tts.write_to_fp(buf)
    return buf.getvalue()


@router.get("", response_model=DisplayRead)
async def display(
    response: Response,
    branch: str | None = Query(default=None, min_length=2, max_length=24),
    user: User = Depends(get_current_user),
    db: AsyncSession = Depends(get_db),
):
    response.headers["Cache-Control"] = "private, no-store"
    branch_data = await resolve_user_branch(db, user, branch)
    cache_key = f"antrian:cache:display:{branch_data.code}"
    redis_client = hub.redis
    if redis_client is not None:
        try:
            cached = await redis_client.get(cache_key)
            if cached:
                return DisplayRead.model_validate_json(cached)
        except Exception:
            pass
    raw_payload = await get_display_payload(db, branch_data)
    lm_rei_data = await get_lm_rei_prices(db=db)
    raw_payload["lm_rei_prices"] = lm_rei_data
    raw_payload["gold_price_history"] = await get_lm_rei_chart_history(db, days=7, today_prices=lm_rei_data)
    payload = DisplayRead.model_validate(raw_payload)
    if redis_client is not None:
        try:
            await redis_client.setex(cache_key, 15, payload.model_dump_json())
        except Exception:
            pass
    return payload


@router.post("/video-playback", response_model=TvVideoPlaybackLeaseRead)
async def tv_video_playback(
    payload: TvVideoPlaybackLeaseRequest,
    branch: str | None = Query(default=None, min_length=2, max_length=24),
    user: User = Depends(get_current_user),
    db: AsyncSession = Depends(get_db),
) -> TvVideoPlaybackLeaseRead:
    await resolve_user_branch(db, user, branch)
    if hub.redis is None:
        raise HTTPException(
            status_code=status.HTTP_503_SERVICE_UNAVAILABLE,
            detail="Pengatur giliran video belum tersedia",
        )
    try:
        lease = await update_video_playback_lease(
            hub.redis,
            user_id=user.id,
            client_id=payload.client_id,
            release=payload.action == "release",
        )
    except RedisError as exc:
        raise HTTPException(
            status_code=status.HTTP_503_SERVICE_UNAVAILABLE,
            detail="Pengatur giliran video sementara tidak tersedia",
        ) from exc
    return TvVideoPlaybackLeaseRead(granted=lease.granted, position=lease.position)


@router.get("/tts")
async def display_tts(text: str = Query(min_length=2, max_length=280)):
    clean = " ".join(text.split())
    if not clean:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Teks pengumuman kosong")
    try:
        audio = await asyncio.to_thread(_synthesize_tts_mp3, clean)
    except Exception as exc:
        raise HTTPException(status_code=status.HTTP_503_SERVICE_UNAVAILABLE, detail="Layanan suara sementara tidak tersedia") from exc
    return Response(content=audio, media_type="audio/mpeg", headers={"Cache-Control": "public, max-age=86400"})
