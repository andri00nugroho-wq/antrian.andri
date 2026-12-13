from __future__ import annotations

import hashlib
import hmac
from types import SimpleNamespace

import httpx
import pytest
from pydantic import SecretStr

from app.services import staff_directory


@pytest.mark.asyncio
async def test_fetch_rei_employees_signs_each_page_and_maps_gateway_fields(monkeypatch: pytest.MonkeyPatch) -> None:
    endpoint = "https://rapig-core.rajaemas.cloud/api/frontoffice/employees"
    api_key = "test-api-key"
    hmac_secret = "test-hmac-secret"
    settings = SimpleNamespace(
        employee_api_url=endpoint,
        employee_api_key=SecretStr(api_key),
        employee_hmac_secret=SecretStr(hmac_secret),
    )
    monkeypatch.setattr(staff_directory, "get_settings", lambda: settings)

    requests: list[httpx.Request] = []

    def handler(request: httpx.Request) -> httpx.Response:
        requests.append(request)
        offset = int(request.url.params["offset"])
        if offset == 0:
            items = [
                {
                    "nip": f"NIP-{index}",
                    "nama_lengkap": f"Pegawai {index}",
                    "jenis_pekerjaan": "kepala_toko" if index == 0 else "kasir",
                    "cabang_toko": "Bandung",
                    "provinsi": "Jawa Barat",
                    "kota": "Bandung",
                    "kecamatan": "Coblong",
                    "status_aktif": index != 1,
                }
                for index in range(500)
            ]
        else:
            items = [
                {
                    "nip": "NIP-500",
                    "nama_lengkap": "Pegawai 500",
                    "jenis_pekerjaan": "penaksir",
                    "cabang_toko": "Bandung",
                    "status_aktif": "aktif",
                }
            ]
        return httpx.Response(
            200,
            json={"data": items, "total": 501, "limit": 500, "offset": offset},
        )

    original_client = httpx.AsyncClient
    monkeypatch.setattr(
        staff_directory.httpx,
        "AsyncClient",
        lambda **kwargs: original_client(transport=httpx.MockTransport(handler), **kwargs),
    )

    entries = await staff_directory.fetch_rei_employees()

    assert len(entries) == 501
    assert entries[0].name == "Pegawai 0"
    assert entries[0].position == "Head Store"
    assert entries[0].employment_status == "Aktif"
    assert entries[1].employment_status == "Nonaktif"
    assert entries[-1].position == "Penaksir"

    assert len(requests) == 2
    assert [int(request.url.params["offset"]) for request in requests] == [0, 500]
    assert all(int(request.url.params["limit"]) == 500 for request in requests)
    assert requests[0].headers["X-Nonce"] != requests[1].headers["X-Nonce"]
    for request in requests:
        timestamp = request.headers["X-Timestamp"]
        nonce = request.headers["X-Nonce"]
        path_query = request.url.raw_path.decode("ascii")
        canonical = "\n".join(
            (
                "GET",
                path_query,
                timestamp,
                nonce,
                hashlib.sha256(b"").hexdigest(),
            )
        )
        expected = hmac.new(hmac_secret.encode(), canonical.encode(), hashlib.sha256).hexdigest()
        assert request.headers["X-API-Key"] == api_key
        assert request.headers["X-Signature"] == expected


@pytest.mark.asyncio
async def test_fetch_rei_employees_requires_api_key_and_hmac_secret(monkeypatch: pytest.MonkeyPatch) -> None:
    settings = SimpleNamespace(
        employee_api_url="",
        employee_api_key=SecretStr("test-api-key"),
        employee_hmac_secret=SecretStr(""),
    )
    monkeypatch.setattr(staff_directory, "get_settings", lambda: settings)

    with pytest.raises(staff_directory.StaffDirectoryError, match="EMPLOYEE_API_KEY dan EMPLOYEE_HMAC_SECRET"):
        await staff_directory.fetch_rei_employees()
