from __future__ import annotations

import os
import time
import uuid
from pathlib import Path

import pytest

from app.api.routes.media import serve_media
from app.config import get_settings
from app.database import SessionLocal
from app.models import MediaAsset
from app.services import media_transcoder


@pytest.mark.asyncio
async def test_ffmpeg_uses_lower_bandwidth_tv_profile(tmp_path, monkeypatch) -> None:
    command = []

    class Process:
        returncode = 0

        async def communicate(self) -> tuple[bytes, bytes]:
            return b"", b""

    async def create_process(*args, **_kwargs):
        command.extend(args)
        Path(args[-1]).write_bytes(b"optimized video")
        return Process()

    monkeypatch.setattr(media_transcoder.asyncio, "create_subprocess_exec", create_process)
    await media_transcoder._run_ffmpeg(tmp_path / "source.mp4", tmp_path / "optimized.mp4")

    assert "min(1280,iw)" in command[command.index("-vf") + 1]
    assert "min(720,ih)" in command[command.index("-vf") + 1]
    assert command[command.index("-maxrate") + 1] == "2500k"
    assert command[command.index("-bufsize") + 1] == "5000k"
    assert command[command.index("-crf") + 1] == "25"
    assert command[command.index("-b:a") + 1] == "96k"


async def _create_pending_asset(clean_db, tmp_path: Path, extension: str = ".webm") -> str:
    filename = f"{uuid.uuid4().hex}{extension}"
    (tmp_path / filename).write_bytes(b"source video")
    async with SessionLocal() as db:
        db.add(
            MediaAsset(
                filename=filename,
                branch_id=clean_db.branch.id,
                uploaded_by=clean_db.admin.id,
                content_type="video/webm" if extension == ".webm" else "video/mp4",
                size_bytes=12,
                transcode_status="pending",
            )
        )
        await db.commit()
    return filename


@pytest.mark.asyncio
async def test_transcode_switches_to_versioned_mp4_and_removes_source(clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    filename = await _create_pending_asset(clean_db, tmp_path)
    original_remove = media_transcoder._remove_stored_file
    deleted_files = []

    async def write_optimized_file(source: Path, destination: Path) -> None:
        destination.write_bytes(b"optimized mp4")

    async def remove_source_after_commit(stored_filename: str) -> None:
        async with SessionLocal() as db:
            asset = await db.get(MediaAsset, filename)
            assert asset is not None
            assert asset.transcode_status == "ready"
        deleted_files.append(stored_filename)
        await original_remove(stored_filename)

    async def no_display_notification(_branch_id) -> None:
        return None

    monkeypatch.setattr(media_transcoder, "_run_ffmpeg", write_optimized_file)
    monkeypatch.setattr(media_transcoder, "_remove_stored_file", remove_source_after_commit)
    monkeypatch.setattr(media_transcoder, "_notify_displays", no_display_notification)

    async with SessionLocal() as db:
        pending_response = await serve_media(filename, v=filename, db=db)
        assert pending_response.headers["cache-control"] == "no-store"

    assert await media_transcoder.process_next_media_asset() is True

    async with SessionLocal() as db:
        asset = await db.get(MediaAsset, filename)
        assert asset is not None
        assert asset.transcode_status == "ready"
        assert asset.content_type == "video/mp4"
        assert asset.playback_filename is not None
        assert not (tmp_path / filename).exists()
        assert (tmp_path / asset.playback_filename).read_bytes() == b"optimized mp4"
        assert deleted_files == [filename]

        playback = await serve_media(filename, v=asset.playback_filename, db=db)
        assert playback.media_type == "video/mp4"
        assert playback.headers["cache-control"] == "public, max-age=31536000, immutable"


@pytest.mark.asyncio
async def test_transcode_failure_keeps_original_for_playback(clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    filename = await _create_pending_asset(clean_db, tmp_path, ".mp4")

    async def fail_transcode(_source: Path, _destination: Path) -> None:
        _destination.write_bytes(b"partial output")
        raise RuntimeError("unsupported test video")

    monkeypatch.setattr(media_transcoder, "_run_ffmpeg", fail_transcode)

    assert await media_transcoder.process_next_media_asset() is True

    async with SessionLocal() as db:
        asset = await db.get(MediaAsset, filename)
        assert asset is not None
        assert asset.transcode_status == "failed"
        assert asset.playback_filename is None
        assert asset.transcode_error == "unsupported test video"
    assert (tmp_path / filename).read_bytes() == b"source video"
    assert not list(tmp_path.glob(".*.mp4.part"))


def test_cleanup_removes_only_stale_worker_files(tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    stale_dir = tmp_path / ".antrian-media-orphan"
    stale_dir.mkdir()
    stale_part = tmp_path / ".orphan.mp4.part"
    stale_part.write_bytes(b"partial")
    active_dir = tmp_path / ".antrian-media-active"
    active_dir.mkdir()
    unrelated = tmp_path / "keep.mp4.part"
    unrelated.write_bytes(b"unrelated")
    old_time = time.time() - media_transcoder._ORPHAN_RETENTION_SECONDS - 1
    os.utime(stale_dir, (old_time, old_time))
    os.utime(stale_part, (old_time, old_time))

    media_transcoder._cleanup_orphaned_media_files()

    assert not stale_dir.exists()
    assert not stale_part.exists()
    assert active_dir.is_dir()
    assert unrelated.is_file()


@pytest.mark.asyncio
async def test_startup_cleanup_removes_sources_for_ready_assets(clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    filename = await _create_pending_asset(clean_db, tmp_path, ".mp4")
    playback_filename = f"{uuid.uuid4().hex}.mp4"
    (tmp_path / playback_filename).write_bytes(b"optimized")
    async with SessionLocal() as db:
        asset = await db.get(MediaAsset, filename)
        assert asset is not None
        asset.transcode_status = "ready"
        asset.playback_filename = playback_filename
        await db.commit()

    await media_transcoder._cleanup_sources_for_ready_media()

    assert not (tmp_path / filename).exists()
    assert (tmp_path / playback_filename).is_file()
