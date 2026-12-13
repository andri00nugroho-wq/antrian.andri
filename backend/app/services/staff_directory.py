from __future__ import annotations

import asyncio
import hashlib
import hmac
import json
import logging
import re
import time
import uuid
from dataclasses import asdict, dataclass
from datetime import datetime, timedelta

import httpx
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from ..config import get_settings
from ..models import Branch, User, UserRole
from ..security import hash_password
from ..state_machine import utcnow
from .realtime import hub

logger = logging.getLogger("antrian.staff_directory")

DEFAULT_STAFF_SHEET_URL = (
    "https://docs.google.com/spreadsheets/d/17UmpSTcOhMStjnbcMdtDbyJwEVw8bilmT58sAVxVeSw/export?format=csv"
)
DEFAULT_EMPLOYEE_API_URL = "https://rapig-core.rajaemas.cloud/api/frontoffice/employees"
DEFAULT_SYNCED_STAFF_PASSWORD = "ReiStaff2026!"
REQUEST_TIMEOUT = httpx.Timeout(15.0, connect=5.0)
_REDIS_CACHE_KEY = "antrian:staff_directory:v1"
_MEM_CACHE: dict[str, object] = {"synced_at": None, "entries": []}


class StaffDirectoryError(RuntimeError):
    def __init__(self, message: str, status_code: int = 502) -> None:
        super().__init__(message)
        self.status_code = status_code


@dataclass(frozen=True)
class StaffSheetEntry:
    nip: str
    name: str
    branch_label: str
    company: str
    sub_division: str
    position: str
    employment_status: str
    phone: str
    email: str


def _normalize_text(value: str) -> str:
    return re.sub(r"[^a-z0-9]+", " ", value.lower()).strip()


def _normalize_phone(value: str) -> str:
    digits = re.sub(r"\D+", "", value)
    if not digits:
        return ""
    if digits.startswith("0"):
        return "62" + digits[1:]
    if digits.startswith("8"):
        return "62" + digits
    return digits


def _build_ionbit_cs_url(base_url: str) -> str:
    clean = base_url.strip().rstrip("/")
    if not clean:
        return ""
    if clean.endswith("/api/v1"):
        return f"{clean}/customer-services"
    if clean.endswith("/customer-services"):
        return clean
    return f"{clean}/api/v1/customer-services"


async def fetch_ionbit_customer_services() -> list[StaffSheetEntry]:
    settings = get_settings()
    api_key = settings.crm_api_key.get_secret_value().strip()
    endpoint = _build_ionbit_cs_url(settings.crm_api_base_url)
    if not endpoint or not api_key:
        raise StaffDirectoryError("Konfigurasi IONBIT CRM API (IONBIT_API_BASE_URL / IONBIT_API_KEY) belum lengkap", status_code=503)

    headers = {"X-API-Key": api_key, "Accept": "application/json"}
    entries: list[StaffSheetEntry] = []
    page = 1
    rate_limit_retries = 0

    try:
        async with httpx.AsyncClient(timeout=REQUEST_TIMEOUT, follow_redirects=True) as client:
            while True:
                response = await client.get(
                    endpoint,
                    headers=headers,
                    params={"per_page": 200, "page": page},
                )
                if response.status_code == 429:
                    rate_limit_retries += 1
                    if rate_limit_retries <= 3:
                        retry_after = max(2, min(30, int(response.headers.get("Retry-After") or 5)))
                        await asyncio.sleep(retry_after)
                        continue
                    raise StaffDirectoryError("API IONBIT rate limit (429) saat mengambil data CS", status_code=429)
                rate_limit_retries = 0
                if response.status_code >= 400:
                    raise StaffDirectoryError(f"API IONBIT mengembalikan status {response.status_code}")

                payload = response.json()
                items = payload.get("data") or []
                meta = payload.get("meta") or {}
                last_page = max(1, int(meta.get("last_page") or 1))

                for item in items:
                    cs_id = item.get("id")
                    name = str(item.get("name") or "").strip()
                    if cs_id is None or not name:
                        continue
                    outlet = item.get("outlet") if isinstance(item.get("outlet"), dict) else None
                    outlet_name = str(outlet.get("name") or "").strip() if outlet else ""
                    raw_email = str(item.get("email") or "").strip().lower()
                    if "@" not in raw_email or " " in raw_email:
                        raw_email = ""
                    entries.append(
                        StaffSheetEntry(
                            nip=f"CS-{cs_id}"[:64],
                            name=name[:120],
                            branch_label=outlet_name[:120],
                            company="Raja Emas Indonesia",
                            sub_division="",
                            position="Customer Service",
                            employment_status="Aktif",
                            phone="",
                            email=raw_email[:255],
                        )
                    )

                if page >= last_page or not items:
                    break
                page += 1
                await asyncio.sleep(0.15)
    except StaffDirectoryError:
        raise
    except httpx.HTTPError as exc:
        raise StaffDirectoryError(f"Gagal mengambil data CS dari API IONBIT: {exc}") from exc

    return entries


def _employee_auth_headers(
    method: str,
    path_query: str,
    api_key: str,
    hmac_secret: str,
    *,
    body: bytes = b"",
) -> dict[str, str]:
    timestamp = str(time.time_ns() // 1_000_000)
    nonce = uuid.uuid4().hex
    canonical = "\n".join(
        (
            method.upper(),
            path_query,
            timestamp,
            nonce,
            hashlib.sha256(body).hexdigest(),
        )
    )
    signature = hmac.new(hmac_secret.encode(), canonical.encode(), hashlib.sha256).hexdigest()
    return {
        "X-API-Key": api_key,
        "X-Timestamp": timestamp,
        "X-Nonce": nonce,
        "X-Signature": signature,
    }


def _employee_status(value: object) -> str:
    if isinstance(value, bool):
        return "Aktif" if value else "Nonaktif"
    if isinstance(value, int) and value in (0, 1):
        return "Aktif" if value == 1 else "Nonaktif"
    normalized = str(value or "").strip()
    active_values = {"aktif", "active", "true", "1", "ya", "yes"}
    inactive_values = {"nonaktif", "inactive", "false", "0", "tidak", "no"}
    if normalized.lower() in active_values:
        return "Aktif"
    if normalized.lower() in inactive_values:
        return "Nonaktif"
    return normalized[:80] or "Tidak diketahui"


def _employee_position(value: object) -> str:
    raw_position = str(value or "").strip()
    normalized = raw_position.lower().replace(" ", "_").replace("-", "_")
    labels = {
        "kasir": "Kasir",
        "penaksir": "Penaksir",
        "kepala_toko": "Head Store",
    }
    return labels.get(normalized, raw_position.replace("_", " ").title()[:160])


async def fetch_rei_employees() -> list[StaffSheetEntry]:
    settings = get_settings()
    endpoint = settings.employee_api_url.strip() or DEFAULT_EMPLOYEE_API_URL
    api_key = settings.employee_api_key.get_secret_value().strip()
    hmac_secret = settings.employee_hmac_secret.get_secret_value().strip()
    if not api_key or not hmac_secret:
        raise StaffDirectoryError(
            "EMPLOYEE_API_KEY dan EMPLOYEE_HMAC_SECRET harus dikonfigurasi",
            status_code=503,
        )

    entries: list[StaffSheetEntry] = []
    limit = 500
    offset = 0

    try:
        async with httpx.AsyncClient(timeout=REQUEST_TIMEOUT, follow_redirects=False) as client:
            while True:
                request = client.build_request(
                    "GET",
                    endpoint,
                    headers={"Accept": "application/json"},
                    params={"limit": limit, "offset": offset},
                )
                path_query = request.url.raw_path.decode("ascii")
                request.headers.update(
                    _employee_auth_headers(
                        request.method,
                        path_query,
                        api_key,
                        hmac_secret,
                        body=request.content,
                    )
                )
                response = await client.send(request)
                if response.status_code >= 400:
                    error_code = ""
                    try:
                        error_payload = response.json()
                    except ValueError:
                        error_payload = {}
                    if isinstance(error_payload, dict):
                        error = error_payload.get("error")
                        if isinstance(error, dict):
                            error_code = str(error.get("code") or "").strip()
                    code_detail = f" ({error_code})" if error_code else ""
                    raise StaffDirectoryError(
                        f"Gateway karyawan mengembalikan status {response.status_code}{code_detail}",
                        status_code=502,
                    )
                try:
                    payload = response.json()
                except ValueError as exc:
                    raise StaffDirectoryError("Gateway karyawan mengembalikan JSON yang tidak valid") from exc
                if not isinstance(payload, dict) or not isinstance(payload.get("data"), list):
                    raise StaffDirectoryError("Format respons Gateway karyawan tidak valid")
                items = payload["data"]
                try:
                    total = int(payload.get("total") or 0)
                except (TypeError, ValueError) as exc:
                    raise StaffDirectoryError("Total data Gateway karyawan tidak valid") from exc
                for item in items:
                    if not isinstance(item, dict):
                        continue
                    nip = str(item.get("nip") or "").strip()
                    name = str(item.get("nama_lengkap") or "").strip()
                    if not nip or not name:
                        continue
                    entries.append(
                        StaffSheetEntry(
                            nip=nip[:64],
                            name=name[:120],
                            branch_label=str(item.get("cabang_toko") or "").strip()[:120],
                            company="Raja Emas Indonesia",
                            sub_division="",
                            position=_employee_position(item.get("jenis_pekerjaan")),
                            employment_status=_employee_status(item.get("status_aktif")),
                            phone="",
                            email="",
                        )
                    )
                offset += len(items)
                if not items or (total and offset >= total) or len(items) < limit:
                    break
                await asyncio.sleep(0.15)
    except StaffDirectoryError:
        raise
    except httpx.HTTPError as exc:
        raise StaffDirectoryError(f"Gagal mengambil data karyawan dari Gateway: {exc}") from exc

    return entries


async def fetch_staff_sheet(sheet_url: str | None = None) -> list[StaffSheetEntry]:
    _ = sheet_url
    return await fetch_rei_employees()


_BRANCH_LABEL_ALIASES: dict[str, set[str]] = {
    "bandung bonjongsoang": {"bandung bojong soang", "bandung bojongsoang"},
    "bekasi cibubur": {"cibubur plaza"},
    "bekasi harapan indah": {"bekasi hi"},
    "bekasi mega bekasi hypermall": {"bekasi mbh"},
    "bogor": {"bogor ps kebon kembang"},
    "bogor surya kencana": {"bogor surken"},
    "jakarta barat cengkareng": {"cengkareng sedayu"},
    "jakarta selatan pejaten": {"pejaten park"},
    "jakarta selatan plaza melawai blok m": {"blok m plaza", "blok m mall"},
    "jakarta selatan plaza melawai blok m 2": {"melawai 2"},
    "jakarta timur pgc": {"pgc cililitan"},
    "jakarta utara itc mangga dua": {"itc mangga2", "itc mangga 2"},
    "rangkas": {"rangkasbitung"},
    "tangerang tangcity 2": {"tangcity mall2", "tangcity mall 2"},
    "surabaya 7 kedung doro": {"surabaya 7 kedungdoro"},
    "medan 5 johor": {"medan 5"},
    "surabaya 5 san antonio": {"surabaya 5"},
    "bali denpasar": {"bali"},
    "bali outlet 2": {"bali 2"},
    "bali outlet 3": {"bali 3"},
    "yogyakarta plaza malioboro": {"yogyakarta", "malioboro"},
    "yogyakarta sleman": {"yogyakarta 2"},
    "jakarta barat mall ciputra grogol": {"ciputra"},
    "jakarta pusat cikini": {"cikini 1"},
    "jakarta selatan mall ambassador kuningan": {"ambassador"},
    "jakarta selatan mall kalibata city": {"kalibata"},
    "kabupaten bekasi aeon mall deltamas cikarang": {"aeon delta mas"},
    "madura bangkalan": {"madura"},
    "medan 6 setiabudi": {"medan setiabudi"},
    "palu sulteng": {"palu"},
    "solo pakuwon mall solo": {"solo"},
    "surabaya 4 ptc": {"surabaya ptc", "surabaya ptc 2"},
    "tangerang selatan pasar modern bintaro jaya": {"bintaro"},
}


def _canonical_branch_text(value: str) -> str:
    text = _normalize_text(value)
    text = re.sub(r"([a-z])(\d+)", r"\1 \2", text)
    replacements = {
        "centre": "center",
        "bonjongsoang": "bojongsoang",
        "bojong soang": "bojongsoang",
        "lubuklinggau": "lubuk linggau",
        "palangkaraya": "palangka raya",
        "kedungdoro": "kedung doro",
        "makasar": "makassar",
    }
    for src, dst in replacements.items():
        text = text.replace(src, dst)
    return re.sub(r"\s+", " ", text).strip()


def _extract_trailing_number(norm_text: str) -> str | None:
    match = re.search(r"(?:^|\s)(\d+)$", norm_text)
    return match.group(1) if match else None


def branch_label_matches(branch_name: str, sheet_label: str) -> bool:
    norm_branch = _canonical_branch_text(branch_name)
    norm_label = _canonical_branch_text(sheet_label)
    if not norm_branch or not norm_label:
        return False
    if norm_branch == norm_label:
        return True

    raw_branch_norm = _normalize_text(branch_name)
    raw_label_norm = _normalize_text(sheet_label)
    aliases = _BRANCH_LABEL_ALIASES.get(raw_branch_norm) or _BRANCH_LABEL_ALIASES.get(norm_branch)
    if aliases and (raw_label_norm in aliases or norm_label in aliases):
        return True

    # Prevent numbered branches/labels from leaking into unnumbered or differently numbered branches
    branch_parts = [part.strip() for part in re.split(r"[-–—]", branch_name) if part.strip()]
    prefix_num = _extract_trailing_number(_canonical_branch_text(branch_parts[0])) if len(branch_parts) > 1 else None
    branch_num = _extract_trailing_number(norm_branch) or prefix_num
    label_num = _extract_trailing_number(norm_label)
    if branch_num != label_num:
        return False

    suffix = _canonical_branch_text(branch_parts[-1]) if len(branch_parts) > 1 else ""
    if suffix and suffix == norm_label:
        return True

    label_tokens = [t for t in norm_label.split() if t != "rei"]
    branch_tokens = [t for t in norm_branch.split() if t != "rei"]
    suffix_tokens = [t for t in suffix.split() if t != "rei"] if suffix else []

    if label_tokens and branch_tokens:
        if "ptc" in label_tokens and "ptc" not in branch_tokens:
            return False
        if label_tokens == branch_tokens:
            return True
        if suffix_tokens and label_tokens == suffix_tokens:
            return True
        if len(label_tokens) >= 2 and set(label_tokens).issubset(set(branch_tokens)):
            return True
        if len(branch_tokens) >= 2 and set(branch_tokens).issubset(set(label_tokens)):
            return True

    return False


def match_branch_staff(branch_name: str, entries: list[StaffSheetEntry]) -> list[StaffSheetEntry]:
    return [entry for entry in entries if entry.branch_label and branch_label_matches(branch_name, entry.branch_label)]


def _serialize_cache(entries: list[StaffSheetEntry], synced_at: datetime) -> str:
    return json.dumps(
        {
            "synced_at": synced_at.isoformat(),
            "entries": [asdict(entry) for entry in entries],
        },
        separators=(",", ":"),
    )


def _deserialize_cache(raw: str | bytes) -> tuple[datetime, list[StaffSheetEntry]] | None:
    try:
        text = raw.decode("utf-8") if isinstance(raw, bytes) else raw
        data = json.loads(text)
        synced_at = datetime.fromisoformat(str(data["synced_at"]))
        entries = [StaffSheetEntry(**item) for item in data.get("entries") or []]
        return synced_at, entries
    except Exception:
        return None


async def _read_cached_entries() -> tuple[str, datetime | None, list[StaffSheetEntry]]:
    mem_synced_at = _MEM_CACHE.get("synced_at")
    mem_entries = _MEM_CACHE.get("entries")
    if isinstance(mem_synced_at, datetime) and isinstance(mem_entries, list) and mem_entries:
        return "memory", mem_synced_at, list(mem_entries)

    redis_client = hub.redis
    if redis_client is not None:
        try:
            raw = await redis_client.get(_REDIS_CACHE_KEY)
            if raw:
                parsed = _deserialize_cache(raw)
                if parsed and parsed[1]:
                    synced_at, entries = parsed
                    _MEM_CACHE["synced_at"] = synced_at
                    _MEM_CACHE["entries"] = entries
                    return "redis", synced_at, entries
        except Exception:
            pass
    return "empty", None, []


async def _write_cached_entries(entries: list[StaffSheetEntry], synced_at: datetime, ttl_seconds: int = 1800) -> None:
    _MEM_CACHE["synced_at"] = synced_at
    _MEM_CACHE["entries"] = entries
    redis_client = hub.redis
    if redis_client is not None:
        try:
            await redis_client.setex(_REDIS_CACHE_KEY, max(60, ttl_seconds), _serialize_cache(entries, synced_at))
        except Exception:
            pass


async def get_staff_directory_entries(
    *,
    force_refresh: bool = False,
    max_age_minutes: int = 30,
    sheet_url: str | None = None,
) -> tuple[str, datetime | None, list[StaffSheetEntry]]:
    source, synced_at, cached_entries = await _read_cached_entries()
    fresh = (
        not force_refresh
        and bool(cached_entries)
        and synced_at is not None
        and synced_at >= utcnow() - timedelta(minutes=max_age_minutes)
    )
    if fresh:
        return source, synced_at, cached_entries

    try:
        entries = await fetch_staff_sheet(sheet_url)
        deduped: dict[str, StaffSheetEntry] = {}
        for entry in entries:
            deduped[entry.nip] = entry
        ordered = sorted(deduped.values(), key=lambda item: (item.branch_label.lower(), item.name.lower()))
        now = utcnow()
        await _write_cached_entries(ordered, now, ttl_seconds=max(300, max_age_minutes * 60))
        return "api_synced", now, ordered
    except StaffDirectoryError as exc:
        logger.warning("API karyawan tidak dapat diakses, memakai cache (%s): %s", len(cached_entries), exc)
        if cached_entries:
            return "cache_fallback", synced_at, cached_entries
        raise


async def sync_staff_directory_to_db(
    db: AsyncSession | None = None,
    *,
    sheet_url: str | None = None,
) -> dict[str, object]:
    _ = db
    _, synced_at, entries = await get_staff_directory_entries(force_refresh=True, sheet_url=sheet_url)
    return {
        "total": len(entries),
        "created": 0,
        "updated": 0,
        "deleted": 0,
        "synced_at": synced_at or utcnow(),
    }


async def ensure_staff_directory_synced(
    db: AsyncSession | None = None,
    *,
    sheet_url: str | None = None,
    max_age_minutes: int = 30,
) -> str:
    _ = db
    source, _, _ = await get_staff_directory_entries(
        force_refresh=False,
        max_age_minutes=max_age_minutes,
        sheet_url=sheet_url,
    )
    return source


async def query_staff_directory_db(
    db: AsyncSession | None = None,
    *,
    branch: str | None = None,
    search: str | None = None,
    limit: int = 50,
    offset: int = 0,
) -> tuple[int, list[StaffSheetEntry]]:
    _ = db
    _, _, entries = await _read_cached_entries()
    branch_term = (branch or "").strip().lower()
    search_term = (search or "").strip().lower()

    filtered = [
        entry
        for entry in entries
        if (not branch_term or branch_term in entry.branch_label.lower())
        and (
            not search_term
            or any(
                search_term in (val or "").lower()
                for val in (
                    entry.name,
                    entry.nip,
                    entry.email,
                    entry.phone,
                    entry.branch_label,
                    entry.position,
                    entry.company,
                )
            )
        )
    ]
    total = len(filtered)
    return total, filtered[offset : offset + limit]


async def sync_branch_staff_from_sheet(
    db: AsyncSession,
    *,
    branch: Branch,
    sheet_url: str | None = None,
    default_password: str = DEFAULT_SYNCED_STAFF_PASSWORD,
    refresh_sheet: bool = True,
) -> dict[str, object]:
    try:
        _, _, entries = await get_staff_directory_entries(
            force_refresh=refresh_sheet,
            max_age_minutes=30,
            sheet_url=sheet_url,
        )
    except StaffDirectoryError as exc:
        logger.warning("Gagal mengambil data karyawan saat sync cabang %s: %s", branch.code, exc)
        entries = []
    matched = [entry for entry in match_branch_staff(branch.name, entries) if entry.email and "@" in entry.email]
    if not matched:
        return {
            "created_count": 0,
            "skipped_count": 0,
            "matched_branch_labels": [],
            "default_password": default_password,
        }

    emails = [entry.email for entry in matched]
    existing_result = await db.execute(select(User.email).where(User.email.in_(emails)))
    existing_emails = {row[0].lower() for row in existing_result.all()}

    created_count = 0
    skipped_count = 0
    matched_labels: set[str] = set()
    password_hash = hash_password(default_password)

    for entry in matched:
        matched_labels.add(entry.branch_label)
        if entry.email in existing_emails:
            skipped_count += 1
            continue
        existing_emails.add(entry.email)
        user = User(
            name=entry.name,
            email=entry.email,
            password_hash=password_hash,
            role=UserRole.STAFF,
            branch_id=branch.id,
            counter_id=None,
            active=False,
        )
        db.add(user)
        created_count += 1

    if created_count:
        await db.flush()

    return {
        "created_count": created_count,
        "skipped_count": skipped_count,
        "matched_branch_labels": sorted(matched_labels),
        "default_password": default_password,
    }


async def sync_all_active_branches_staff(db: AsyncSession) -> int:
    branches = (await db.execute(select(Branch).where(Branch.active))).scalars().all()
    total_created = 0
    for branch in branches:
        res = await sync_branch_staff_from_sheet(db, branch=branch, refresh_sheet=False)
        total_created += int(res.get("created_count") or 0)
    return total_created
