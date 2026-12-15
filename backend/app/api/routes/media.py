import asyncio
import ipaddress
import os
import re
import socket
import tempfile
import uuid
from pathlib import Path
from urllib.parse import urlsplit

import httpx
from fastapi import APIRouter, Depends, File, HTTPException, Query, UploadFile, status
from fastapi.responses import FileResponse, RedirectResponse
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from ...config import get_settings
from ...database import get_db
from ...models import MediaAsset, User, UserRole
from ...schemas import MediaUploadRead
from ...security import BranchScope, get_branch_scope, require_superadmin
from ...services.activity_service import record_activity
from ...services.media_storage import media_directory
from ...services.s3_storage import (
    S3StorageError,
    delete_s3_object,
    presign_s3_get_url,
    upload_file_to_s3,
)

router = APIRouter(tags=["Media"])
_FILENAME = re.compile(r"[a-f0-9]{32}\.(?:mp4|webm)")
_CHUNK_SIZE = 64 * 1024
_MEDIA_TYPES = {".mp4": "video/mp4", ".webm": "video/webm"}


def valid_media_signature(extension: str, prefix: bytes) -> bool:
    if extension == ".mp4":
        return len(prefix) >= 12 and prefix[4:8] == b"ftyp"
    return prefix.startswith(b"\x1aE\xdf\xa3")


async def _ensure_safe_external_url(url: str) -> tuple[str, str]:
    parsed = urlsplit(url)
    hostname = (parsed.hostname or "").strip()
    if parsed.scheme != "https" or not hostname or parsed.username or parsed.password:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="URL video eksternal harus menggunakan HTTPS yang valid",
        )
    try:
        ip_obj = ipaddress.ip_address(hostname)
        ips = [ip_obj]
    except ValueError:
        try:
            infos = await asyncio.get_running_loop().getaddrinfo(hostname, parsed.port or 443, type=socket.SOCK_STREAM)
            ips = [ipaddress.ip_address(info[4][0]) for info in infos]
        except OSError as exc:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Host URL video eksternal tidak dapat diresolusi",
            ) from exc
    if not ips or any(
        ip.is_private or ip.is_loopback or ip.is_link_local or ip.is_multicast or ip.is_reserved or ip.is_unspecified
        for ip in ips
    ):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="URL video eksternal mengarah ke alamat jaringan yang tidak diizinkan",
        )
    path_ext = Path(parsed.path).suffix.lower()
    return url, path_ext if path_ext in _MEDIA_TYPES else ""


async def ingest_external_media_url(
    url: str,
    *,
    actor: User,
    branch_id: uuid.UUID | None,
    db: AsyncSession,
) -> str:
    """Download an external MP4/WebM video once into local/S3 storage without re-encoding."""
    current_url = url.strip()
    max_bytes = get_settings().media_max_bytes
    directory = media_directory()
    temporary_path: Path | None = None
    destination: Path | None = None
    uploaded_to_s3 = False
    filename = ""
    final_extension = ""
    size = 0
    prefix = b""

    try:
        async with httpx.AsyncClient(timeout=httpx.Timeout(120.0, connect=10.0), follow_redirects=False) as client:
            for _ in range(4):
                safe_url, path_ext = await _ensure_safe_external_url(current_url)
                async with client.stream("GET", safe_url) as resp:
                    if resp.status_code in {301, 302, 303, 307, 308}:
                        location = resp.headers.get("Location", "").strip()
                        if not location:
                            raise HTTPException(
                                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                                detail="Redirect URL video eksternal tidak valid",
                            )
                        current_url = location
                        continue
                    if resp.status_code >= 400:
                        raise HTTPException(
                            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                            detail=f"Gagal mengunduh video dari URL eksternal (HTTP {resp.status_code})",
                        )
                    content_type = resp.headers.get("Content-Type", "").split(";")[0].strip().lower()
                    ct_ext = next((ext for ext, mime in _MEDIA_TYPES.items() if mime == content_type), "")
                    final_extension = ct_ext or path_ext
                    if final_extension not in _MEDIA_TYPES:
                        raise HTTPException(
                            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                            detail="URL eksternal harus mengarah ke file video MP4 atau WebM",
                        )
                    content_length_raw = resp.headers.get("Content-Length")
                    if content_length_raw:
                        try:
                            if int(content_length_raw) > max_bytes:
                                raise HTTPException(
                                    status_code=status.HTTP_413_CONTENT_TOO_LARGE,
                                    detail="Ukuran video eksternal melebihi batas",
                                )
                        except ValueError:
                            pass
                    with tempfile.NamedTemporaryFile(dir=directory, prefix="ingest-", suffix=".part", delete=False) as temporary:
                        temporary_path = Path(temporary.name)
                        async for chunk in resp.aiter_bytes(_CHUNK_SIZE):
                            size += len(chunk)
                            if size > max_bytes:
                                raise HTTPException(
                                    status_code=status.HTTP_413_CONTENT_TOO_LARGE,
                                    detail="Ukuran video eksternal melebihi batas",
                                )
                            if len(prefix) < 16:
                                prefix += chunk[: 16 - len(prefix)]
                            temporary.write(chunk)
                        temporary.flush()
                        os.fsync(temporary.fileno())
                    break
            else:
                raise HTTPException(
                    status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                    detail="Terlalu banyak redirect pada URL video eksternal",
                )

        if not valid_media_signature(final_extension, prefix):
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Isi file dari URL eksternal bukan video MP4 atau WebM yang valid",
            )

        filename = f"{uuid.uuid4().hex}{final_extension}"
        destination = directory / filename
        if temporary_path is not None:
            os.replace(temporary_path, destination)
            temporary_path = None

        if get_settings().s3_enabled:
            try:
                await upload_file_to_s3(destination, filename, _MEDIA_TYPES[final_extension])
                uploaded_to_s3 = True
            except S3StorageError as exc:
                raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=str(exc)) from exc
            finally:
                destination.unlink(missing_ok=True)

        asset = MediaAsset(
            filename=filename,
            playback_filename=filename,
            branch_id=branch_id,
            uploaded_by=actor.id,
            content_type=_MEDIA_TYPES[final_extension],
            size_bytes=size,
            transcode_status="ready",
        )
        db.add(asset)
        await db.flush()
        await record_activity(
            db,
            actor=actor,
            branch_id=asset.branch_id,
            action="media.ingested_url",
            entity_type="media",
            entity_id=asset.filename,
            summary=f"Video {_MEDIA_TYPES[final_extension]} diunduh dari URL eksternal tanpa konversi",
            metadata={
                "source_url": current_url[:500],
                "content_type": asset.content_type,
                "size_bytes": asset.size_bytes,
                "storage": "s3" if uploaded_to_s3 else "local",
                "transcoded": False,
            },
        )
        return f"/api/media/{filename}"
    except Exception:
        if destination is not None:
            destination.unlink(missing_ok=True)
        if uploaded_to_s3 and filename:
            try:
                await delete_s3_object(filename)
            except Exception:
                pass
        raise
    finally:
        if temporary_path is not None:
            temporary_path.unlink(missing_ok=True)


async def _save_uploaded_media(
    file: UploadFile,
    actor: User,
    branch_id: uuid.UUID | None,
    db: AsyncSession,
) -> MediaUploadRead:
    extension = Path(file.filename or "").suffix.lower()
    if extension not in _MEDIA_TYPES:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Hanya file MP4 atau WebM yang diizinkan")
    if file.content_type not in set(_MEDIA_TYPES.values()):
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Tipe file harus video MP4 atau WebM")
    max_bytes = get_settings().media_max_bytes
    if file.size is not None and file.size > max_bytes:
        raise HTTPException(status_code=status.HTTP_413_CONTENT_TOO_LARGE, detail="Ukuran video melebihi batas")
    directory = media_directory()
    final_extension = extension
    filename = f"{uuid.uuid4().hex}{final_extension}"
    destination = directory / filename
    temporary_path: Path | None = None
    size = 0
    prefix = b""
    try:
        with tempfile.NamedTemporaryFile(dir=directory, prefix="upload-", suffix=".part", delete=False) as temporary:
            temporary_path = Path(temporary.name)
            while chunk := await file.read(_CHUNK_SIZE):
                size += len(chunk)
                if size > max_bytes:
                    raise HTTPException(status_code=status.HTTP_413_CONTENT_TOO_LARGE, detail="Ukuran video melebihi batas")
                if len(prefix) < 16:
                    prefix += chunk[: 16 - len(prefix)]
                temporary.write(chunk)
            temporary.flush()
            os.fsync(temporary.fileno())
        if not valid_media_signature(extension, prefix):
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Isi file bukan video MP4 atau WebM yang valid")

        if temporary_path is not None:
            os.replace(temporary_path, destination)
            temporary_path = None

        uploaded_to_s3 = False
        if get_settings().s3_enabled:
            try:
                await upload_file_to_s3(destination, filename, _MEDIA_TYPES[final_extension])
                uploaded_to_s3 = True
            except S3StorageError as exc:
                raise HTTPException(
                    status_code=status.HTTP_502_BAD_GATEWAY,
                    detail=str(exc),
                ) from exc
            finally:
                destination.unlink(missing_ok=True)

        asset = MediaAsset(
            filename=filename,
            playback_filename=filename,
            branch_id=branch_id,
            uploaded_by=actor.id,
            content_type=_MEDIA_TYPES[final_extension],
            size_bytes=size,
            transcode_status="ready",
        )
        db.add(asset)
        await db.flush()
        await record_activity(
            db,
            actor=actor,
            branch_id=asset.branch_id,
            action="media.uploaded",
            entity_type="media",
            entity_id=asset.filename,
            summary=f"Video {_MEDIA_TYPES[final_extension]} diunggah",
            metadata={
                "content_type": asset.content_type,
                "size_bytes": asset.size_bytes,
                "storage": "s3" if uploaded_to_s3 else "local",
            },
        )
        await db.commit()
    except Exception:
        destination.unlink(missing_ok=True)
        if locals().get("uploaded_to_s3"):
            try:
                await delete_s3_object(filename)
            except Exception:
                pass
        raise
    finally:
        await file.close()
        if temporary_path is not None:
            temporary_path.unlink(missing_ok=True)
    return MediaUploadRead(
        url=f"/api/media/{filename}",
        filename=filename,
        content_type=_MEDIA_TYPES[final_extension],
        size_bytes=size,
    )


@router.post("/admin/media", response_model=MediaUploadRead, status_code=status.HTTP_201_CREATED)
async def upload_media(
    file: UploadFile = File(...),
    scope: BranchScope = Depends(get_branch_scope),
    db: AsyncSession = Depends(get_db),
):
    branch = getattr(scope, "branch", None)
    branch_id = None if scope.user.role == UserRole.SUPERADMIN or branch is None else branch.id
    return await _save_uploaded_media(file, scope.user, branch_id, db)


@router.post("/superadmin/media", response_model=MediaUploadRead, status_code=status.HTTP_201_CREATED)
async def upload_superadmin_media(
    file: UploadFile = File(...),
    actor: User = Depends(require_superadmin),
    db: AsyncSession = Depends(get_db),
):
    return await _save_uploaded_media(file, actor, None, db)


@router.get("/media/{filename}")
async def serve_media(
    filename: str,
    v: str | None = Query(default=None, max_length=48),
    db: AsyncSession = Depends(get_db),
):
    if not _FILENAME.fullmatch(filename):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Media tidak ditemukan")
    asset = await db.scalar(select(MediaAsset).where(MediaAsset.filename == filename))
    if asset is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Media tidak ditemukan")
    playback_filename = asset.playback_filename or asset.filename
    cache_headers = {"Cache-Control": "no-store"}
    if asset.transcode_status == "ready" and v == playback_filename:
        cache_headers["Cache-Control"] = "public, max-age=31536000, immutable"
    path = media_directory() / playback_filename
    if path.is_file():
        return FileResponse(
            path,
            media_type=_MEDIA_TYPES[path.suffix],
            headers=cache_headers,
        )
    if get_settings().s3_enabled:
        return RedirectResponse(
            url=presign_s3_get_url(playback_filename),
            status_code=status.HTTP_307_TEMPORARY_REDIRECT,
            headers={"Cache-Control": "private, no-store"},
        )
    raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Media tidak ditemukan")
