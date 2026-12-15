import os
import tempfile
from dataclasses import dataclass
from pathlib import Path

import pytest_asyncio
from httpx import ASGITransport, AsyncClient

_fd, _db_path = tempfile.mkstemp(prefix="antrian-test-", suffix=".sqlite")
os.close(_fd)
os.environ["SECRET_KEY"] = "test-secret-key-with-at-least-32-characters"
os.environ["ENVIRONMENT"] = "development"
os.environ["DATABASE_URL"] = f"sqlite+aiosqlite:///{_db_path}"
os.environ["REDIS_URL"] = "redis://127.0.0.1:1/0"
os.environ["DIAL_API_ENABLED"] = "false"
os.environ["MONITOR_CS_ENABLED"] = "false"
os.environ["CRM_API_ENABLED"] = "false"
os.environ["SHORTENER_ENABLED"] = "false"
os.environ["S3_ENDPOINT"] = ""
os.environ["S3_BUCKET"] = ""

from app.database import Base, SessionLocal, engine  # noqa: E402
from app.main import app  # noqa: E402
from app.models import Branch, Counter, Service, User, UserRole  # noqa: E402
from app.security import get_current_user  # noqa: E402
from app.services.branch_service import ensure_default_branch  # noqa: E402
from app.services.settings_service import ensure_defaults, invalidate_settings_cache  # noqa: E402


@dataclass
class SeedData:
    branch: Branch
    services: dict[str, Service]
    counters: dict[str, Counter]
    admin: User
    staff: User

    @property
    def counter_a(self) -> Counter:
        return self.counters["A"]


@pytest_asyncio.fixture(autouse=True)
async def clean_db():
    invalidate_settings_cache()
    async with engine.begin() as connection:
        await connection.run_sync(Base.metadata.drop_all)
        await connection.run_sync(Base.metadata.create_all)
    async with SessionLocal() as db:
        branch = await ensure_default_branch(db)
        await ensure_defaults(db)
        services = {
            code: Service(branch_id=branch.id, code=code, name=name, avg_duration_minutes=duration, sort_order=order)
            for order, (code, name, duration) in enumerate(
                (("A", "JUAL", 10), ("B", "CEK BARANG", 8), ("C", "BELI", 12), ("D", "TANYA HARGA", 6)), 1
            )
        }
        db.add_all(services.values())
        await db.flush()
        counters = {
            code: Counter(branch_id=branch.id, name=f"Loket {index}", service_id=services[code].id)
            for index, code in enumerate(("A", "B", "C", "D"), 1)
        }
        db.add_all(counters.values())
        await db.flush()
        admin = User(name="Admin", email="admin@example.com", password_hash="unused", role=UserRole.ADMIN, branch_id=branch.id, active=True)
        staff = User(
            name="Staff",
            email="staff@example.com",
            password_hash="unused",
            role=UserRole.STAFF,
            branch_id=branch.id,
            counter_id=counters["A"].id,
            active=True,
        )
        db.add_all([admin, staff])
        await db.commit()
        seed = SeedData(branch=branch, services=services, counters=counters, admin=admin, staff=staff)
    yield seed
    app.dependency_overrides.clear()


@pytest_asyncio.fixture
async def client():
    async with AsyncClient(transport=ASGITransport(app=app), base_url="http://test") as test_client:
        yield test_client


def use_user(user: User) -> None:
    app.dependency_overrides[get_current_user] = lambda: user


def pytest_sessionfinish(session, exitstatus):
    try:
        Path(_db_path).unlink(missing_ok=True)
    except PermissionError:
        pass
