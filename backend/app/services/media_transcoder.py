from __future__ import annotations

import asyncio
import logging
import os
import shutil
import signal
import stat
import tempfile
import time
import uuid
from pathlib import Path

import httpx
import imageio_ffmpeg
from sqlalchemy import select, update

from ..config import get_settings
from ..database import SessionLocal, engine
from ..models import Branch, MediaAsset
from .media_storage import media_directory
from .realtime import hub
from .s3_storage import delete_s3_object, presign_s3_get_url, upload_file_to_s3

logger = logging.getLogger(__name__)
_PENDING = "pending"
_PROCESSING = "processing"
_READY = "ready"
_FAILED = "failed"
_TEMP_DIR_PREFIX = ".antrian-media-"
_ORPHAN_RETENTION_SECONDS = 24 * 60 * 60
_JOB_COOLDOWN_SECONDS = 1
_POLL_INTERVAL_SECONDS = 2


def _optimized_filename(filename: str) -> str:
    asset_id = uuid.uuid5(uuid.NAMESPACE_URL, f"antrian-media:{filename}")
    return f"{asset_id.hex}.mp4"


async def _download_s3_file(filename: str, destination: Path) -> None:
    async with httpx.AsyncClient(timeout=httpx.Timeout(300.0, connect=10.0)) as client:
        async with client.stream("GET", presign_s3_get_url(filename)) as response:
            response.raise_for_status()
            with destination.open("wb") as target:
                async for chunk in response.aiter_bytes(256 * 1024):
                    target.write(chunk)


async def _run_ffmpeg(source: Path, destination: Path) -> None:
    scale_filter = (
        "scale=w='min(1280,iw)':h='min(720,ih)':"
        "force_original_aspect_ratio=decrease:force_divisible_by=2"
    )
    process = await asyncio.create_subprocess_exec(
        imageio_ffmpeg.get_ffmpeg_exe(),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostats",
        "-y",
        "-threads",
        "1",
        "-i",
        str(source),
        "-map",
        "0:v:0",
        "-map",
        "0:a?",
        "-sn",
        "-dn",
        "-vf",
        scale_filter,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "25",
        "-maxrate",
        "2500k",
        "-bufsize",
        "5000k",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
        str(destination),
        stdout=asyncio.subprocess.DEVNULL,
        stderr=asyncio.subprocess.PIPE,
    )
    try:
        _, stderr = await asyncio.wait_for(process.communicate(), timeout=1800)
    except TimeoutError as exc:
        process.kill()
        await process.communicate()
        raise RuntimeError("Konversi video melewati batas 30 menit") from exc
    if process.returncode:
        detail = (stderr or b"").decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"FFmpeg gagal (kode {process.returncode}): {detail[-1000:]}")
    if not destination.is_file() or destination.stat().st_size == 0:
        raise RuntimeError("FFmpeg tidak menghasilkan file video")


async def _transcode_asset(filename: str, optimized_filename: str) -> int:
    settings = get_settings()
    media_dir = media_directory()
    with tempfile.TemporaryDirectory(prefix=_TEMP_DIR_PREFIX, dir=media_dir) as temp_dir:
        temp_path = Path(temp_dir)
        if settings.s3_enabled:
            source = temp_path / f"source{Path(filename).suffix}"
            await _download_s3_file(filename, source)
            output = temp_path / "optimized.mp4"
        else:
            local_source = media_dir / filename
            if not local_source.is_file():
                raise FileNotFoundError(f"File sumber tidak ditemukan: {filename}")
            source = local_source
            output = media_dir / f".{optimized_filename}.part"

        try:
            await _run_ffmpeg(source, output)
            output_size = output.stat().st_size
            if settings.s3_enabled:
                await upload_file_to_s3(output, optimized_filename, "video/mp4")
            else:
                destination = media_dir / optimized_filename
                os.replace(output, destination)
            return output_size
        finally:
            if not settings.s3_enabled:
                output.unlink(missing_ok=True)


async def _remove_stored_file(filename: str) -> None:
    if get_settings().s3_enabled:
        await delete_s3_object(filename)
    else:
        (media_directory() / filename).unlink(missing_ok=True)


async def _mark_failed(filename: str, error: Exception) -> None:
    async with SessionLocal() as db:
        asset = await db.get(MediaAsset, filename)
        if asset and asset.transcode_status == _PROCESSING:
            asset.transcode_status = _FAILED
            asset.transcode_error = str(error)[:500]
            await db.commit()


async def _notify_displays(branch_id: uuid.UUID | None) -> None:
    async with SessionLocal() as db:
        if branch_id is None:
            branch_codes = list(
                (await db.scalars(select(Branch.code).where(Branch.active.is_(True)))).all()
            )
        else:
            branch_code = await db.scalar(select(Branch.code).where(Branch.id == branch_id))
            branch_codes = [branch_code] if branch_code else []
    for branch_code in branch_codes:
        await hub.publish(f"display.{branch_code}", "display.updated", {"reason": "media_optimized"})


async def reset_interrupted_media_transcodes() -> None:
    async with SessionLocal() as db:
        await db.execute(
            update(MediaAsset)
            .where(MediaAsset.transcode_status == _PROCESSING)
            .values(transcode_status=_PENDING, transcode_error=None)
        )
        await db.commit()


async def _cleanup_sources_for_ready_media() -> None:
    async with SessionLocal() as db:
        filenames = list(
            (
                await db.scalars(
                    select(MediaAsset.filename)
                    .where(
                        MediaAsset.transcode_status == _READY,
                        MediaAsset.playback_filename.is_not(None),
                        MediaAsset.playback_filename != MediaAsset.filename,
                    )
                    .order_by(MediaAsset.filename)
                )
            ).all()
        )
    for filename in filenames:
        try:
            await _remove_stored_file(filename)
        except Exception:
            logger.exception("Penghapusan video sumber lama gagal untuk %s", filename)


def _cleanup_orphaned_media_files() -> None:
    media_dir = media_directory()
    cutoff = time.time() - _ORPHAN_RETENTION_SECONDS
    for path in media_dir.iterdir():
        try:
            path_stat = path.lstat()
        except FileNotFoundError:
            continue
        is_worker_temp_dir = stat.S_ISDIR(path_stat.st_mode) and path.name.startswith(_TEMP_DIR_PREFIX)
        is_partial_output = (
            stat.S_ISREG(path_stat.st_mode)
            and path.name.startswith(".")
            and path.name.endswith(".mp4.part")
        )
        if not (is_worker_temp_dir or is_partial_output) or path_stat.st_mtime >= cutoff:
            continue
        try:
            if is_worker_temp_dir:
                shutil.rmtree(path)
            else:
                path.unlink()
        except FileNotFoundError:
            pass


async def process_next_media_asset() -> bool:
    async with SessionLocal() as db:
        result = await db.execute(
            select(MediaAsset)
            .where(MediaAsset.transcode_status == _PENDING)
            .order_by(MediaAsset.created_at, MediaAsset.filename)
            .limit(1)
            .with_for_update(skip_locked=True)
        )
        asset = result.scalar_one_or_none()
        if asset is None:
            return False
        filename = asset.filename
        branch_id = asset.branch_id
        optimized_filename = _optimized_filename(filename)
        asset.transcode_status = _PROCESSING
        asset.transcode_error = None
        await db.commit()

    committed = False
    try:
        output_size = await _transcode_asset(filename, optimized_filename)
        async with SessionLocal() as db:
            asset = await db.get(MediaAsset, filename)
            if asset is None or asset.transcode_status != _PROCESSING:
                raise RuntimeError("Status aset berubah saat proses konversi")
            asset.playback_filename = optimized_filename
            asset.content_type = "video/mp4"
            asset.size_bytes = output_size
            asset.transcode_status = _READY
            asset.transcode_error = None
            await db.commit()
        committed = True
    except Exception as exc:
        logger.exception("Optimasi video gagal untuk %s", filename)
        if not committed:
            try:
                await _remove_stored_file(optimized_filename)
            except Exception:
                logger.exception("Pembersihan hasil konversi gagal untuk %s", filename)
            try:
                await _mark_failed(filename, exc)
            except Exception:
                logger.exception("Pencatatan kegagalan konversi gagal untuk %s", filename)
        return True

    try:
        await _notify_displays(branch_id)
    except Exception:
        logger.exception("Pembaruan tampilan TV setelah optimasi gagal untuk %s", filename)
    try:
        await _remove_stored_file(filename)
    except Exception:
        logger.exception("Penghapusan video sumber setelah optimasi gagal untuk %s", filename)
    logger.info("Video %s siap diputar sebagai %s (%s byte)", filename, optimized_filename, output_size)
    return True


async def run_media_worker() -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")
    _cleanup_orphaned_media_files()
    await reset_interrupted_media_transcodes()
    await _cleanup_sources_for_ready_media()
    await hub.startup()
    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        try:
            loop.add_signal_handler(sig, stop.set)
        except NotImplementedError:
            pass
    try:
        while not stop.is_set():
            try:
                processed = await process_next_media_asset()
            except Exception:
                logger.exception("Pemrosesan antrean optimasi video gagal")
                processed = False
            try:
                timeout = _JOB_COOLDOWN_SECONDS if processed else _POLL_INTERVAL_SECONDS
                await asyncio.wait_for(stop.wait(), timeout=timeout)
            except TimeoutError:
                pass
    finally:
        await hub.shutdown()
        await engine.dispose()
