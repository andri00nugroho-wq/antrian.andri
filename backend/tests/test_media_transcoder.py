from __future__ import annotations

import uuid
from pathlib import Path

import pytest

from app.api.routes.media import serve_media
from app.config import get_settings
from app.database import SessionLocal
from app.models import MediaAsset
from app.services import media_transcoder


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
async def test_transcode_switches_to_versioned_mp4_and_keeps_source_backup(clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    filename = await _create_pending_asset(clean_db, tmp_path)

    async def write_optimized_file(source: Path, destination: Path) -> None:
        destination.write_bytes(b"optimized mp4")

    async def no_display_notification(_branch_id) -> None:
        return None

    monkeypatch.setattr(media_transcoder, "_run_ffmpeg", write_optimized_file)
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
        assert (tmp_path / filename).read_bytes() == b"source video"
        assert (tmp_path / asset.playback_filename).read_bytes() == b"optimized mp4"

        playback = await serve_media(filename, v=asset.playback_filename, db=db)
        assert playback.media_type == "video/mp4"
        assert playback.headers["cache-control"] == "public, max-age=31536000, immutable"


@pytest.mark.asyncio
async def test_transcode_failure_keeps_original_for_playback(clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    filename = await _create_pending_asset(clean_db, tmp_path, ".mp4")

    async def fail_transcode(_source: Path, _destination: Path) -> None:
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
