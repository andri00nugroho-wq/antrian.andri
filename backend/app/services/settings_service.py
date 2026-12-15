import time
import uuid
from typing import Any

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from ..models import BranchSetting, Setting

DEFAULT_SETTINGS: dict[str, Any] = {
    "business_name": "Sistem Antrian Emas",
    "business_address": "",
    "opening_time": "08:00",
    "closing_time": "17:00",
    "reminder_threshold": 2,
    "reminder_enabled": True,
    "tv_video_enabled": False,
    "tv_video_url": "",
    "tv_video_title": "Informasi Raja Emas Indonesia",
    "gold_prices_enabled": True,
    "wa_templates": {
        "services": "Halo {nama}! Silakan pilih layanan dengan membalas kode atau nomor:\n\n{daftar_layanan}",
        "expired": "Sesi pilihan layanan telah kedaluwarsa. Silakan scan QR terbaru di kiosk.",
        "ticket": "Nomor antrian: {nomor_antrian}\nNama customer: {nama}\nNomor HP: {hp}\nJenis transaksi: {layanan}\nLink live tracing nomor antrian: {link}",
        "called": "Nomor antrian *{nomor_antrian}*, giliran Anda!\nSilakan menuju {loket} sekarang.",
        "reminder": "Halo {nama}, tinggal {posisi} antrian lagi untuk nomor *{kode}*. Mohon bersiap.",
        "completed": "Nomor antrian *{nomor_antrian}* telah selesai dilayani.\nMohon berikan penilaian Anda melalui tautan berikut: {link_penilaian}",
        "survey": "Bagaimana pelayanan kami? Balas dengan angka 1 (sangat kurang) sampai 5 (sangat puas).",
    },
    "wa_meta_templates": {
        "ticket": "",
        "called": "",
        "reminder": "",
        "completed": "",
    },
}


class SafeDict(dict):
    def __missing__(self, key: str) -> str:
        return ""


def render_template(template: str, values: dict[str, Any]) -> str:
    try:
        return template.format_map(SafeDict(values))
    except (ValueError, KeyError):
        return template


async def ensure_defaults(db: AsyncSession) -> None:
    result = await db.execute(select(Setting))
    existing = {setting.key for setting in result.scalars()}
    for key, value in DEFAULT_SETTINGS.items():
        if key not in existing:
            db.add(Setting(key=key, value=value))


async def get_setting(db: AsyncSession, key: str, default: Any = None, *, branch_id: uuid.UUID | None = None) -> Any:
    if branch_id:
        branch_value = await db.scalar(select(BranchSetting.value).where(BranchSetting.branch_id == branch_id, BranchSetting.key == key))
        if branch_value is not None:
            return branch_value
    result = await db.execute(select(Setting.value).where(Setting.key == key))
    value = result.scalar_one_or_none()
    return default if value is None else value


_SETTINGS_CACHE_TTL_SECONDS = 30.0
_global_settings_cache: tuple[float, dict[str, Any]] | None = None
_branch_settings_cache: dict[uuid.UUID, tuple[float, dict[str, Any]]] = {}


def invalidate_settings_cache(branch_id: uuid.UUID | None = None) -> None:
    global _global_settings_cache
    if branch_id is None:
        _global_settings_cache = None
        _branch_settings_cache.clear()
        return
    _branch_settings_cache.pop(branch_id, None)


async def get_settings_map(db: AsyncSession, *, branch_id: uuid.UUID | None = None) -> dict[str, Any]:
    global _global_settings_cache
    now = time.monotonic()
    if branch_id:
        cached_branch = _branch_settings_cache.get(branch_id)
        if cached_branch and (now - cached_branch[0]) < _SETTINGS_CACHE_TTL_SECONDS:
            return dict(cached_branch[1])
    elif _global_settings_cache and (now - _global_settings_cache[0]) < _SETTINGS_CACHE_TTL_SECONDS:
        return dict(_global_settings_cache[1])

    if _global_settings_cache and (now - _global_settings_cache[0]) < _SETTINGS_CACHE_TTL_SECONDS:
        base_values = dict(_global_settings_cache[1])
    else:
        base_values = dict(DEFAULT_SETTINGS)
        result = await db.execute(select(Setting))
        base_values.update({setting.key: setting.value for setting in result.scalars()})
        _global_settings_cache = (now, dict(base_values))

    if branch_id:
        branch_result = await db.execute(select(BranchSetting).where(BranchSetting.branch_id == branch_id))
        base_values.update({setting.key: setting.value for setting in branch_result.scalars()})
        _branch_settings_cache[branch_id] = (now, dict(base_values))
    return base_values


async def load_settings_by_branch(
    db: AsyncSession,
    branch_ids: list[uuid.UUID],
) -> dict[uuid.UUID, dict[str, Any]]:
    """Load global + per-branch settings in 2 queries total for all requested branches."""
    global _global_settings_cache
    now = time.monotonic()
    base_values = dict(DEFAULT_SETTINGS)
    global_rows = await db.execute(select(Setting))
    base_values.update({setting.key: setting.value for setting in global_rows.scalars()})
    _global_settings_cache = (now, dict(base_values))

    if not branch_ids:
        return {}

    per_branch: dict[uuid.UUID, dict[str, Any]] = {bid: dict(base_values) for bid in branch_ids}
    branch_rows = await db.execute(select(BranchSetting).where(BranchSetting.branch_id.in_(branch_ids)))
    for setting in branch_rows.scalars():
        per_branch[setting.branch_id][setting.key] = setting.value
    for bid, merged in per_branch.items():
        _branch_settings_cache[bid] = (now, dict(merged))
    return per_branch


async def set_settings(db: AsyncSession, values: dict[str, Any], *, branch_id: uuid.UUID | None = None) -> None:
    allowed = set(DEFAULT_SETTINGS)
    unknown = set(values) - allowed
    if unknown:
        from fastapi import HTTPException, status

        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=f"Pengaturan tidak dikenal: {', '.join(sorted(unknown))}")
    for key, value in values.items():
        if branch_id:
            setting = await db.get(BranchSetting, (branch_id, key))
            if setting:
                setting.value = value
            else:
                db.add(BranchSetting(branch_id=branch_id, key=key, value=value))
        else:
            setting = await db.get(Setting, key)
            if setting:
                setting.value = value
            else:
                db.add(Setting(key=key, value=value))
    invalidate_settings_cache(branch_id)
