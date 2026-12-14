import re
import uuid
from datetime import UTC, datetime
from types import SimpleNamespace

import httpx
import pytest
from conftest import use_user
from fastapi import HTTPException
from pydantic import SecretStr
from sqlalchemy import select

from app.api.routes import admin as admin_routes
from app.api.routes import superadmin as superadmin_routes
from app.api.routes.media import upload_media
from app.api.routes.realtime import authorize_channel, counter_user_is_authorized
from app.config import get_settings
from app.database import SessionLocal
from app.models import Branch, Counter, Service, User, UserRole
from app.services import gold_price_service, rei_branches
from app.services.branch_service import STANDARD_SERVICE_NAMES, ensure_standard_services
from app.services.gold_price_service import PriceCache, filter_gold_prices, get_gold_prices
from app.services.queue_service import create_ticket
from app.services.rei_branches import ReiBranch, ReiBranchError, fetch_rei_branches, normalize_rei_branches

MP4_PREFIX = b"\x00\x00\x00\x18ftypisom" + b"\x00" * 52
WEBM_PREFIX = b"\x1aE\xdf\xa3" + b"\x00" * 60


async def create_superadmin() -> User:
    async with SessionLocal() as db:
        user = User(
            name="Superadmin Test",
            email="superadmin@example.com",
            password_hash="unused",
            role=UserRole.SUPERADMIN,
            active=True,
        )
        db.add(user)
        await db.commit()
        await db.refresh(user)
        return user


async def create_second_branch(client, *, code: str = "CAB2") -> dict:
    response = await client.post(
        "/api/superadmin/branches",
        json={
            "code": code,
            "name": f"Cabang {code}",
            "gold_karat_region": "batam",
            "gold_buyback_region": "sumatera-bali",
            "active": True,
        },
    )
    assert response.status_code == 201, response.text
    return response.json()


@pytest.mark.asyncio
async def test_superadmin_authorization_and_branch_creation(client, clean_db) -> None:
    use_user(clean_db.admin)
    assert (await client.get("/api/superadmin/dashboard")).status_code == 403
    assert (await client.get("/api/superadmin/branches")).status_code == 403
    assert (await client.get("/api/superadmin/users")).status_code == 403

    superadmin = await create_superadmin()
    use_user(superadmin)
    dashboard = await client.get("/api/superadmin/dashboard")
    assert dashboard.status_code == 200
    assert dashboard.json()["branches"] == 1

    branch = await create_second_branch(client)
    assert branch["code"] == "CAB2"
    assert branch["gold_karat_region"] == "batam"
    assert branch["gold_buyback_region"] == "sumatera-bali"

    async with SessionLocal() as db:
        services = (
            await db.execute(select(Service).where(Service.branch_id == uuid.UUID(branch["id"])))
        ).scalars().all()
    assert {service.code: service.name for service in services} == STANDARD_SERVICE_NAMES

    duplicate = await client.post(
        "/api/superadmin/branches",
        json={"code": "CAB2", "name": "Duplikat"},
    )
    assert duplicate.status_code == 409
    invalid_region = await client.post(
        "/api/superadmin/branches",
        json={"code": "CAB3", "name": "Wilayah Salah", "gold_karat_region": "tidak-ada"},
    )
    assert invalid_region.status_code == 422


@pytest.mark.asyncio
async def test_superadmin_tv_video_accepts_youtube_url(client, clean_db) -> None:
    superadmin = await create_superadmin()
    use_user(superadmin)

    response = await client.put(
        "/api/superadmin/tv-video",
        json={
            "enabled": True,
            "url": "https://youtu.be/AbCdEfGhI_1?t=30",
            "title": "Informasi Cabang",
        },
    )
    assert response.status_code == 200
    assert response.json()["url"] == "https://www.youtube.com/watch?v=AbCdEfGhI_1"
    assert response.json()["enabled"] is True

    invalid = await client.put(
        "/api/superadmin/tv-video",
        json={
            "enabled": True,
            "url": "https://www.youtube.com/channel/UCexample",
            "title": "Link tidak valid",
        },
    )
    assert invalid.status_code == 422


@pytest.mark.asyncio
async def test_branch_admin_cannot_read_or_modify_another_branch(client, clean_db) -> None:
    superadmin = await create_superadmin()
    use_user(superadmin)
    second_branch = await create_second_branch(client)
    second_services = await client.get("/api/admin/services", params={"branch": "CAB2"})
    assert second_services.status_code == 200
    second_service_id = second_services.json()[0]["id"]

    use_user(clean_db.staff)
    cross_branch_ticket = await client.post(
        "/api/tickets/backup",
        json={"service_id": second_service_id, "customer_name": "Salah Cabang"},
    )
    assert cross_branch_ticket.status_code == 404

    use_user(clean_db.admin)
    denied = await client.get("/api/admin/services", params={"branch": "CAB2"})
    assert denied.status_code == 403
    assert (await client.patch(f"/api/admin/services/{second_service_id}", json={"active": False})).status_code == 404
    assert (await client.delete(f"/api/admin/services/{second_service_id}")).status_code == 404

    async with SessionLocal() as db:
        first_ticket = await create_ticket(
            db,
            clean_db.services["A"].id,
            customer_name="Pelanggan Pusat",
            branch_id=clean_db.branch.id,
        )
        second_service = await db.get(Service, uuid.UUID(second_service_id))
        second_ticket = await create_ticket(
            db,
            second_service.id,
            customer_name="Pelanggan Cabang Dua",
            branch_id=second_service.branch_id,
        )
        await db.commit()
        first_ticket_id = first_ticket.id
        second_ticket_id = second_ticket.id

    tickets = await client.get("/api/admin/tickets")
    assert tickets.status_code == 200
    assert tickets.json()["total"] == 1
    assert tickets.json()["items"][0]["id"] == str(first_ticket_id)
    assert (await client.get("/api/reports/daily")).json()["totals"]["total"] == 1

    use_user(superadmin)
    second_tickets = await client.get("/api/admin/tickets", params={"branch": "CAB2"})
    assert second_tickets.status_code == 200
    assert second_tickets.json()["total"] == 1
    assert second_tickets.json()["items"][0]["id"] == str(second_ticket_id)
    assert second_tickets.json()["items"][0]["branch_id"] == second_branch["id"]
    assert (await client.get("/api/reports/daily", params={"branch": "CAB2"})).json()["totals"]["total"] == 1

    display = await client.get("/api/display", params={"branch": "CAB2"})
    assert display.status_code == 200
    assert display.json()["branch"]["code"] == "CAB2"
    assert [item["ticket_code"] for item in display.json()["next"]] == [second_ticket.ticket_code]


@pytest.mark.asyncio
async def test_superadmin_counter_branch_id_scope_and_branch_admin_access(client, clean_db) -> None:
    superadmin = await create_superadmin()
    use_user(superadmin)
    branch = await create_second_branch(client)

    counters = await client.get("/api/admin/counters", params={"branch_id": branch["id"]})
    assert counters.status_code == 200
    assert counters.json()
    assert all(counter["branch_id"] == branch["id"] for counter in counters.json())

    created = await client.post(
        "/api/admin/counters",
        params={"branch_id": branch["id"]},
        json={"name": "Counter Cabang Dua"},
    )
    assert created.status_code == 201, created.text
    assert created.json()["branch_id"] == branch["id"]

    use_user(clean_db.admin)
    denied = await client.get("/api/admin/counters", params={"branch_id": branch["id"]})
    assert denied.status_code == 403


@pytest.mark.asyncio
async def test_monitor_cs_counter_source_disables_local_crud(client, clean_db, monkeypatch) -> None:
    use_user(await create_superadmin())
    monkeypatch.setattr(admin_routes, "get_settings", lambda: SimpleNamespace(monitor_cs_enabled=True))
    branch_id = str(clean_db.branch.id)
    counter_id = str(clean_db.counter_a.id)

    source = await client.get("/api/admin/counters/source", params={"branch_id": branch_id})
    assert source.status_code == 200
    assert source.json() == {"source": "monitor_cs"}

    created = await client.post(
        "/api/admin/counters",
        params={"branch_id": branch_id},
        json={"name": "Counter Lokal"},
    )
    assert created.status_code == 409
    updated = await client.patch(
        f"/api/admin/counters/{counter_id}",
        params={"branch_id": branch_id},
        json={"name": "Counter Diubah"},
    )
    assert updated.status_code == 409
    deleted = await client.delete(
        f"/api/admin/counters/{counter_id}",
        params={"branch_id": branch_id},
    )
    assert deleted.status_code == 409


@pytest.mark.asyncio
async def test_last_superadmin_and_branch_admin_are_protected(client, clean_db) -> None:
    superadmin = await create_superadmin()
    use_user(superadmin)
    assert (await client.patch(f"/api/superadmin/users/{superadmin.id}", json={"active": False})).status_code == 409
    assert (await client.delete(f"/api/superadmin/users/{superadmin.id}")).status_code == 409
    assert (await client.patch(f"/api/superadmin/users/{clean_db.admin.id}", json={"active": False})).status_code == 409
    assert (await client.delete(f"/api/superadmin/users/{clean_db.admin.id}")).status_code == 409

    second_admin = await client.post(
        "/api/superadmin/users",
        json={
            "name": "Admin Cadangan",
            "email": "admin2@example.com",
            "password": "test-only-password-123",
            "role": "admin",
            "branch_id": str(clean_db.branch.id),
            "active": True,
        },
    )
    assert second_admin.status_code == 201, second_admin.text
    deactivated = await client.patch(
        f"/api/superadmin/users/{clean_db.admin.id}",
        json={"active": False},
    )
    assert deactivated.status_code == 200

    invalid_counter = await client.post(
        "/api/superadmin/users",
        json={
            "name": "Staff Salah Loket",
            "email": "staff-invalid@example.com",
            "password": "test-only-password-123",
            "role": "staff",
            "branch_id": str(clean_db.branch.id),
            "counter_id": str(uuid.uuid4()),
        },
    )
    assert invalid_counter.status_code == 422


@pytest.mark.asyncio
async def test_standard_service_catalog_is_enforced(client, clean_db) -> None:
    use_user(clean_db.admin)
    services = await client.get("/api/admin/services")
    assert services.status_code == 200
    assert {item["code"]: item["name"] for item in services.json()} == STANDARD_SERVICE_NAMES

    invalid_create = await client.post(
        "/api/admin/services",
        json={"code": "E", "name": "LAYANAN BARU"},
    )
    assert invalid_create.status_code == 422
    duplicate = await client.post(
        "/api/admin/services",
        json={"code": "A", "name": "JUAL"},
    )
    assert duplicate.status_code == 409

    service_id = clean_db.services["A"].id
    assert (await client.patch(f"/api/admin/services/{service_id}", json={"name": "BELI"})).status_code == 422
    assert (await client.patch(f"/api/admin/services/{service_id}", json={"code": "Z"})).status_code == 422
    assert (await client.delete(f"/api/admin/services/{service_id}")).status_code == 409
    allowed = await client.patch(
        f"/api/admin/services/{service_id}",
        json={"avg_duration_minutes": 15, "sort_order": 2, "active": True},
    )
    assert allowed.status_code == 200
    assert allowed.json()["avg_duration_minutes"] == 15

    async with SessionLocal() as db:
        legacy = Service(
            branch_id=clean_db.branch.id,
            code="X",
            name="LAYANAN LAMA",
            avg_duration_minutes=5,
            active=True,
        )
        standard = await db.get(Service, service_id)
        standard.name = "NAMA SALAH"
        db.add(legacy)
        await db.flush()
        await ensure_standard_services(db, clean_db.branch.id)
        await db.commit()
        assert legacy.active is False
        assert standard.name == "JUAL"


@pytest.mark.asyncio
@pytest.mark.parametrize(
    ("filename", "content_type", "content"),
    [
        ("video.mp4", "video/mp4", MP4_PREFIX),
        ("video.webm", "video/webm", WEBM_PREFIX),
    ],
)
async def test_media_upload_persists_and_supports_ranges(
    client,
    clean_db,
    tmp_path,
    monkeypatch,
    filename: str,
    content_type: str,
    content: bytes,
) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    use_user(clean_db.admin)
    response = await client.post("/api/admin/media", files={"file": (filename, content, content_type)})
    assert response.status_code == 201, response.text
    uploaded = response.json()
    assert re.fullmatch(r"[a-f0-9]{32}\.(?:mp4|webm)", uploaded["filename"])
    assert uploaded["url"] == f"/api/media/{uploaded['filename']}"
    assert uploaded["size_bytes"] == len(content)
    assert (tmp_path / uploaded["filename"]).read_bytes() == content

    full = await client.get(uploaded["url"])
    assert full.status_code == 200
    assert full.content == content
    assert full.headers["accept-ranges"] == "bytes"
    partial = await client.get(uploaded["url"], headers={"Range": "bytes=0-15"})
    assert partial.status_code == 206
    assert partial.content == content[:16]
    assert partial.headers["content-range"] == f"bytes 0-15/{len(content)}"


@pytest.mark.asyncio
@pytest.mark.parametrize(
    ("filename", "content_type", "content"),
    [
        ("video.mp4", "video/mp4", b"bukan video"),
        ("video.webm", "video/webm", MP4_PREFIX),
        ("video.mp4", "text/plain", MP4_PREFIX),
        ("video.exe", "video/mp4", MP4_PREFIX),
    ],
)
async def test_media_upload_rejects_invalid_files(
    client,
    clean_db,
    tmp_path,
    monkeypatch,
    filename: str,
    content_type: str,
    content: bytes,
) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    use_user(clean_db.admin)
    response = await client.post("/api/admin/media", files={"file": (filename, content, content_type)})
    assert response.status_code == 422
    assert list(tmp_path.iterdir()) == []


@pytest.mark.asyncio
async def test_media_upload_blocks_traversal_and_cleans_partial_uploads(
    client, clean_db, tmp_path, monkeypatch
) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    monkeypatch.setattr(get_settings(), "media_max_bytes", 131072)

    class ChunkedUpload:
        filename = "video.mp4"
        content_type = "video/mp4"
        size = None

        def __init__(self) -> None:
            self.chunks = iter([MP4_PREFIX] + [b"x" * 65536] * 3)
            self.closed = False

        async def read(self, _size: int) -> bytes:
            return next(self.chunks, b"")

        async def close(self) -> None:
            self.closed = True

    upload = ChunkedUpload()
    async with SessionLocal() as db:
        with pytest.raises(HTTPException) as error:
            await upload_media(upload, SimpleNamespace(user=clean_db.admin), db)
    assert error.value.status_code == 413
    assert upload.closed is True
    assert list(tmp_path.iterdir()) == []

    use_user(clean_db.admin)
    traversal = await client.get("/api/media/%2e%2e%2fsecret.mp4")
    assert traversal.status_code == 404


@pytest.mark.asyncio
async def test_uploaded_video_url_is_accepted_but_unmanaged_paths_are_rejected(client, clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    use_user(clean_db.admin)
    uploaded = await client.post("/api/admin/media", files={"file": ("video.mp4", MP4_PREFIX, "video/mp4")})
    assert uploaded.status_code == 201
    accepted = await client.put(
        "/api/admin/settings",
        json={"settings": {"tv_video_url": uploaded.json()["url"]}},
    )
    assert accepted.status_code == 200
    missing = await client.put(
        "/api/admin/settings",
        json={"settings": {"tv_video_url": f"/api/media/{'a' * 32}.mp4"}},
    )
    assert missing.status_code == 404
    for invalid in ("/api/media/video.mp4", "/api/media/../video.mp4", "javascript:alert(1)"):
        response = await client.put("/api/admin/settings", json={"settings": {"tv_video_url": invalid}})
        assert response.status_code == 422


def full_price_data() -> dict:
    return {
        "diperbarui": "2026-11-27T10:00:00Z",
        "sumber": "uji",
        "mata_uang": "IDR",
        "satuan": "gram",
        "tabel": {
            "karat": {
                "judul": "Harga per Karat",
                "kolom": ["produk", "harga"],
                "wilayah": [
                    {"id": region, "nama": region, "harga": [{"produk": "K24", "harga": 2100000}]}
                    for region in gold_price_service.KARAT_REGIONS
                ],
            },
            "kami-beli": {
                "judul": "Harga Kami Beli",
                "kolom": ["produk", "harga"],
                "wilayah": [
                    {"id": region, "nama": region, "harga": [{"produk": "K24", "harga": 2000000}]}
                    for region in gold_price_service.BUYBACK_REGIONS
                ],
            },
        },
    }


@pytest.mark.asyncio
async def test_gold_price_cache_filters_each_branch_without_contamination(monkeypatch) -> None:
    data = full_price_data()
    monkeypatch.setattr(gold_price_service, "_cache", PriceCache(data=data, fetched_at=datetime.now(UTC)))

    jawa = await get_gold_prices(karat_region="jawa", buyback_region="jawa")
    batam = await get_gold_prices(karat_region="batam", buyback_region="sumatera-bali")
    assert [item["id"] for item in jawa["tabel"]["karat"]["wilayah"]] == ["jawa"]
    assert [item["id"] for item in jawa["tabel"]["kami-beli"]["wilayah"]] == ["jawa"]
    assert [item["id"] for item in batam["tabel"]["karat"]["wilayah"]] == ["batam"]
    assert [item["id"] for item in batam["tabel"]["kami-beli"]["wilayah"]] == ["sumatera-bali"]
    assert len(data["tabel"]["karat"]["wilayah"]) == len(gold_price_service.KARAT_REGIONS)
    assert filter_gold_prices(data) == data


@pytest.mark.asyncio
async def test_inactive_branch_or_counter_blocks_staff_and_worker(client, clean_db) -> None:
    use_user(clean_db.staff)
    async with SessionLocal() as db:
        branch = await db.get(Branch, clean_db.branch.id)
        branch.active = False
        staff = await db.get(User, clean_db.staff.id)
        await db.commit()
        await db.refresh(staff, ["branch"])
    use_user(staff)
    assert (await client.post("/api/tickets/backup", json={"service_id": str(clean_db.services["A"].id)})).status_code == 403

    async with SessionLocal() as db:
        branch = await db.get(Branch, clean_db.branch.id)
        branch.active = True
        counter = await db.get(Counter, clean_db.counters["A"].id)
        counter.active = False
        staff = await db.get(User, clean_db.staff.id)
        await db.commit()
        await db.refresh(staff, ["branch"])
    use_user(staff)
    assert (await client.post("/api/tickets/backup", json={"service_id": str(clean_db.services["A"].id)})).status_code == 403


@pytest.mark.asyncio
async def test_counter_websocket_authorization_is_revoked(client, clean_db) -> None:
    use_user(clean_db.staff)
    created = await client.post("/api/tickets/backup", json={"service_id": str(clean_db.services["A"].id)})
    assert created.status_code == 201
    channel = f"counter.{clean_db.counters['A'].id}"
    ticket_response = await client.post("/api/realtime/ticket", json={"channel": channel})
    assert ticket_response.status_code == 200
    ticket = ticket_response.json()["ticket"]
    assert await authorize_channel(channel, ticket)

    async with SessionLocal() as db:
        staff = await db.get(User, clean_db.staff.id)
        staff.active = False
        await db.commit()
    assert not await authorize_channel(channel, ticket)
    assert not await counter_user_is_authorized(clean_db.staff.id, channel)

    async with SessionLocal() as db:
        staff = await db.get(User, clean_db.staff.id)
        staff.active = True
        counter = await db.get(Counter, clean_db.counters["A"].id)
        counter.active = False
        await db.commit()
    assert not await counter_user_is_authorized(clean_db.staff.id, channel)


@pytest.mark.asyncio
async def test_uploaded_media_cannot_be_reused_across_branches(client, clean_db, tmp_path, monkeypatch) -> None:
    monkeypatch.setattr(get_settings(), "media_dir", str(tmp_path))
    use_user(clean_db.admin)
    uploaded = await client.post("/api/admin/media", files={"file": ("pusat.mp4", MP4_PREFIX, "video/mp4")})
    assert uploaded.status_code == 201

    superadmin = await create_superadmin()
    use_user(superadmin)
    second_branch = await create_second_branch(client)
    second_admin = await client.post(
        "/api/superadmin/users",
        json={
            "name": "Admin Cabang Dua",
            "email": "cab2-admin@example.com",
            "password": "test-only-password-123",
            "role": "admin",
            "branch_id": second_branch["id"],
            "active": True,
        },
    )
    assert second_admin.status_code == 201
    async with SessionLocal() as db:
        second_admin_user = await db.get(User, uuid.UUID(second_admin.json()["id"]))
        await db.refresh(second_admin_user, ["branch"])
    use_user(second_admin_user)
    denied = await client.put(
        "/api/admin/settings",
        json={"settings": {"tv_video_url": uploaded.json()["url"]}},
    )
    assert denied.status_code == 403

    use_user(superadmin)
    global_upload = await client.post("/api/admin/media", files={"file": ("global.webm", WEBM_PREFIX, "video/webm")})
    assert global_upload.status_code == 201
    use_user(second_admin_user)
    allowed = await client.put(
        "/api/admin/settings",
        json={"settings": {"tv_video_url": global_upload.json()["url"]}},
    )
    assert allowed.status_code == 200


@pytest.mark.asyncio
async def test_existing_account_can_be_promoted_to_superadmin(clean_db) -> None:
    from app.manage import promote_superadmin

    await promote_superadmin(clean_db.admin.email)
    async with SessionLocal() as db:
        user = await db.get(User, clean_db.admin.id)
        assert user.role == UserRole.SUPERADMIN
        assert user.branch_id is None
        assert user.counter_id is None
        assert user.active is True


def rei_test_settings(*, api_key: str = "test-only-directory-key", url: str = "https://branches.example/api") -> SimpleNamespace:
    return SimpleNamespace(rei_branch_api_key=SecretStr(api_key), rei_branch_api_url=url)


def mock_rei_http(monkeypatch, handler) -> None:
    client_type = httpx.AsyncClient

    def create_client(**kwargs):
        return client_type(transport=httpx.MockTransport(handler), **kwargs)

    monkeypatch.setattr(rei_branches.httpx, "AsyncClient", create_client)


@pytest.mark.parametrize(
    "payload",
    [
        [{"id": 2, "code": "lpg", "name": "Lampung"}],
        {"data": [{"branch_id": "2", "branch_code": "LPG", "branch_name": "Lampung"}]},
        {"items": [{"id": "2", "kode": "LPG", "nama": "Lampung"}]},
        {"success": True, "data": {"branches": [{"id": "2", "kode_cabang": "LPG", "nama_cabang": "Lampung"}]}},
    ],
)
def test_rei_branch_response_normalization(payload) -> None:
    branches = normalize_rei_branches(payload)
    assert len(branches) == 1
    assert branches[0].code == "LPG"
    assert branches[0].name == "Lampung"
    assert branches[0].source_id == "2"


@pytest.mark.parametrize(
    "payload",
    [
        {"unexpected": []},
        {"success": False, "message": "ditolak"},
        [{"id": "1", "code": "LPG", "name": "Lampung"}, {"id": "2", "code": "LPG", "name": "Duplikat"}],
        [{"id": "1", "code": "LPG"}],
    ],
)
def test_rei_branch_response_rejects_invalid_data(payload) -> None:
    with pytest.raises(ReiBranchError):
        normalize_rei_branches(payload)


@pytest.mark.asyncio
async def test_rei_branch_client_uses_bearer_key_without_exposing_it(monkeypatch) -> None:
    settings = rei_test_settings()
    requests = []

    def handler(request):
        requests.append(request)
        return httpx.Response(200, json={"data": [{"id": "1", "code": "PUSAT", "name": "Pusat"}]})

    mock_rei_http(monkeypatch, handler)
    branches = await fetch_rei_branches(settings)
    assert branches == [ReiBranch(source_id="1", code="PUSAT", name="Pusat")]
    assert requests[0].headers["authorization"] == "Bearer test-only-directory-key"
    assert requests[0].headers["accept"] == "application/json"
    assert "test-only-directory-key" not in repr(branches)


@pytest.mark.asyncio
async def test_rei_branch_client_handles_missing_key_auth_failure_and_timeout(monkeypatch) -> None:
    with pytest.raises(ReiBranchError) as missing:
        await fetch_rei_branches(rei_test_settings(api_key=""))
    assert missing.value.status_code == 503

    def unauthorized(request):
        return httpx.Response(401, json={"message": "test-only-directory-key tidak valid"})

    with monkeypatch.context() as patch:
        mock_rei_http(patch, unauthorized)
        with pytest.raises(ReiBranchError) as rejected:
            await fetch_rei_branches(rei_test_settings())
    assert rejected.value.status_code == 502
    assert "test-only-directory-key" not in str(rejected.value)

    def timeout(request):
        raise httpx.ReadTimeout("timeout", request=request)

    with monkeypatch.context() as patch:
        mock_rei_http(patch, timeout)
        with pytest.raises(ReiBranchError) as timed_out:
            await fetch_rei_branches(rei_test_settings())
    assert timed_out.value.status_code == 504


@pytest.mark.asyncio
async def test_rei_branch_directory_requires_superadmin_and_marks_local_matches(client, clean_db, monkeypatch) -> None:
    async def remote_branches():
        return [ReiBranch("1", "PUSAT", "Pusat"), ReiBranch("2", "LPG", "Lampung")]

    monkeypatch.setattr(superadmin_routes, "fetch_rei_branches", remote_branches)
    use_user(clean_db.admin)
    assert (await client.get("/api/superadmin/rei-branches")).status_code == 403

    superadmin = await create_superadmin()
    use_user(superadmin)
    response = await client.get("/api/superadmin/rei-branches")
    assert response.status_code == 200, response.text
    items = {item["code"]: item for item in response.json()["items"]}
    assert items["PUSAT"]["linked"] is True
    assert items["PUSAT"]["local_branch_id"] == str(clean_db.branch.id)
    assert items["LPG"]["linked"] is False
    assert items["LPG"]["local_branch_id"] is None


@pytest.mark.asyncio
async def test_rei_branch_directory_maps_upstream_errors(client, clean_db, monkeypatch) -> None:
    async def unavailable():
        raise ReiBranchError("Direktori belum dikonfigurasi.", status_code=503)

    monkeypatch.setattr(superadmin_routes, "fetch_rei_branches", unavailable)
    superadmin = await create_superadmin()
    use_user(superadmin)
    response = await client.get("/api/superadmin/rei-branches")
    assert response.status_code == 503
    assert response.json()["detail"] == "Direktori belum dikonfigurasi."


@pytest.mark.asyncio
async def test_branch_onboarding_creates_or_matches_branch_and_binds_admin(client, clean_db) -> None:
    use_user(clean_db.admin)
    payload = {
        "branch": {
            "code": "LPG",
            "name": "Lampung",
            "gold_karat_region": "bali-sumatera-lombok-bangka",
            "gold_buyback_region": "sumatera-bali",
            "active": True,
        },
        "admin": {
            "name": "Admin Lampung",
            "email": "admin.lampung@example.com",
            "password": "test-only-password-123",
            "active": True,
        },
    }
    assert (await client.post("/api/superadmin/branch-onboarding", json=payload)).status_code == 403

    superadmin = await create_superadmin()
    use_user(superadmin)
    created = await client.post("/api/superadmin/branch-onboarding", json=payload)
    assert created.status_code == 201, created.text
    result = created.json()
    assert result["branch_created"] is True
    assert result["branch"]["code"] == "LPG"
    assert result["user"]["role"] == "admin"
    assert result["user"]["branch_id"] == result["branch"]["id"]
    assert result["user"]["counter_id"] is None

    async with SessionLocal() as db:
        services = (await db.execute(select(Service).where(Service.branch_id == uuid.UUID(result["branch"]["id"])))).scalars().all()
    assert {service.code: service.name for service in services} == STANDARD_SERVICE_NAMES

    second_payload = {
        **payload,
        "branch": {**payload["branch"], "name": "Nama Berbeda", "gold_karat_region": "batam"},
        "admin": {**payload["admin"], "name": "Admin Cadangan", "email": "admin.lampung.2@example.com"},
    }
    matched = await client.post("/api/superadmin/branch-onboarding", json=second_payload)
    assert matched.status_code == 201, matched.text
    matched_result = matched.json()
    assert matched_result["branch_created"] is False
    assert matched_result["branch"]["id"] == result["branch"]["id"]
    assert matched_result["branch"]["name"] == "Lampung"
    assert matched_result["branch"]["gold_karat_region"] == "bali-sumatera-lombok-bangka"
    assert matched_result["user"]["branch_id"] == result["branch"]["id"]


@pytest.mark.asyncio
async def test_branch_onboarding_rolls_back_new_branch_when_email_is_duplicate(client, clean_db) -> None:
    superadmin = await create_superadmin()
    use_user(superadmin)
    response = await client.post(
        "/api/superadmin/branch-onboarding",
        json={
            "branch": {"code": "NEW", "name": "Cabang Baru"},
            "admin": {
                "name": "Admin Duplikat",
                "email": clean_db.admin.email,
                "password": "test-only-password-123",
                "active": True,
            },
        },
    )
    assert response.status_code == 409
    async with SessionLocal() as db:
        assert await db.scalar(select(Branch.id).where(Branch.code == "NEW")) is None
