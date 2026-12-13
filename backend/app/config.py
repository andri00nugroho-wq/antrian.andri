from __future__ import annotations

import re
from functools import lru_cache

from pydantic import AliasChoices, EmailStr, Field, SecretStr, TypeAdapter, field_validator, model_validator
from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    model_config = SettingsConfigDict(env_file=".env", extra="ignore", case_sensitive=False)

    app_name: str = "Sistem Antrian"
    environment: str = "development"
    database_url: str = "postgresql+asyncpg://antrian:antrian@localhost:5432/antrian"
    redis_url: str = "redis://localhost:6379/0"
    secret_key: SecretStr
    cors_origins: str = "http://localhost:3000"
    access_token_minutes: int = 480

    admin_email: str = ""
    admin_password: SecretStr = SecretStr("")

    dial_api_enabled: bool = False
    dial_api_url: str = "https://api.dial.id/waba/v2/message"
    dial_api_key: SecretStr = SecretStr("")
    dial_api_password: SecretStr = SecretStr("")
    dial_client_sid: str = ""
    tiket_workers_enabled: bool = False
    tiket_workers_api_url: str = "http://host.docker.internal:8000"
    tiket_workers_api_key: SecretStr = SecretStr("")
    shortener_enabled: bool = False
    shortener_api_url: str = "https://worker.rajaemas.cloud/api/shorten"
    shortener_api_key: SecretStr = SecretStr("")
    monitor_cs_enabled: bool = False
    monitor_cs_poll_enabled: bool = False
    monitor_cs_api_base_url: str = "https://monitor-cs.rajaemas.cloud/api/antrian/v1"
    monitor_cs_api_key: SecretStr = Field(
        default=SecretStr(""),
        validation_alias=AliasChoices(
            "MONITOR_CS_API_KEY",
            "RAJAEMAS_ANTRIAN_KEY",
            "monitor_cs_api_key",
        ),
    )
    dial_id_webhook_secret: SecretStr = Field(
        default=SecretStr(""),
        validation_alias=AliasChoices(
            "DIAL_WEBHOOK_SECRET",
            "DIAL_ID_WEBHOOK_SECRET",
            "dial_id_webhook_secret",
        ),
    )
    rei_branch_api_url: str = "https://rei-api.rajaemas.dev/api/branches.php"
    rei_branch_api_key: SecretStr = SecretStr("")
    employee_api_url: str = ""
    employee_api_key: SecretStr = SecretStr("")
    employee_hmac_secret: SecretStr = SecretStr("")
    crm_api_enabled: bool = True
    crm_api_base_url: str = Field(
        default="",
        validation_alias=AliasChoices("CRM_API_BASE_URL", "IONBIT_API_BASE_URL", "crm_api_base_url"),
    )
    crm_api_key: SecretStr = Field(
        default=SecretStr(""),
        validation_alias=AliasChoices("CRM_API_KEY", "IONBIT_API_KEY", "crm_api_key"),
    )
    crm_customer_sync_interval_seconds: int = 180
    public_base_url: str = "http://localhost:3000"
    tracking_base_url: str = ""
    business_timezone: str = "Asia/Jakarta"

    @property
    def effective_tracking_base_url(self) -> str:
        return (self.tracking_base_url or self.public_base_url).rstrip("/")
    media_dir: str = ""
    media_max_bytes: int = 104_857_600
    s3_endpoint: str = ""
    s3_bucket: str = ""
    s3_access_key_id: SecretStr = SecretStr("")
    s3_secret_access_key: SecretStr = SecretStr("")
    s3_region: str = "us-east-1"
    s3_prefix: str = "antrian/media"
    s3_presign_ttl_seconds: int = 3600

    @property
    def s3_enabled(self) -> bool:
        return bool(
            self.s3_endpoint.strip()
            and self.s3_bucket.strip()
            and self.s3_access_key_id.get_secret_value().strip()
            and self.s3_secret_access_key.get_secret_value().strip()
        )

    @field_validator("media_max_bytes")
    @classmethod
    def validate_media_size(cls, value: int) -> int:
        if not 1_048_576 <= value <= 524_288_000:
            raise ValueError("MEDIA_MAX_BYTES harus antara 1 MB dan 500 MB")
        return value

    @field_validator("secret_key")
    @classmethod
    def validate_secret_key(cls, value: SecretStr) -> SecretStr:
        if len(value.get_secret_value()) < 32:
            raise ValueError("SECRET_KEY harus minimal 32 karakter")
        return value

    @field_validator("database_url")
    @classmethod
    def normalize_database_url(cls, value: str) -> str:
        if value.startswith("postgresql://"):
            return value.replace("postgresql://", "postgresql+asyncpg://", 1)
        if value.startswith("postgresql+psycopg://"):
            return value.replace("postgresql+psycopg://", "postgresql+asyncpg://", 1)
        if value.startswith("sqlite://") and "+aiosqlite" not in value:
            return value.replace("sqlite://", "sqlite+aiosqlite://", 1)
        return value

    @model_validator(mode="after")
    def validate_configuration(self) -> Settings:
        if bool(self.admin_email) != bool(self.admin_password.get_secret_value()):
            raise ValueError("ADMIN_EMAIL dan ADMIN_PASSWORD harus diisi bersama")
        if self.admin_email:
            TypeAdapter(EmailStr).validate_python(self.admin_email)
        if self.admin_password and len(self.admin_password.get_secret_value()) < 10:
            raise ValueError("ADMIN_PASSWORD minimal 10 karakter")
        dial_id_secret = self.dial_id_webhook_secret.get_secret_value()
        if dial_id_secret and len(dial_id_secret) < 32:
            raise ValueError("DIAL_WEBHOOK_SECRET minimal 32 karakter")
        if self.dial_api_enabled:
            missing = [
                name
                for name, value in (
                    ("DIAL_API_URL", self.dial_api_url),
                    ("DIAL_API_KEY", self.dial_api_key.get_secret_value()),
                    ("DIAL_API_PASSWORD", self.dial_api_password.get_secret_value()),
                    ("DIAL_CLIENT_SID", self.dial_client_sid),
                )
                if not value
            ]
            if missing:
                raise ValueError(f"Konfigurasi Dial.id API belum lengkap: {', '.join(missing)}")
            if self.environment == "production" and not self.dial_api_url.startswith("https://"):
                raise ValueError("DIAL_API_URL production harus menggunakan HTTPS")
        if self.shortener_enabled:
            if not self.shortener_api_url or not self.shortener_api_key.get_secret_value():
                raise ValueError("SHORTENER_API_URL dan SHORTENER_API_KEY wajib diisi saat SHORTENER_ENABLED=true")
            if self.environment == "production" and not self.shortener_api_url.startswith("https://"):
                raise ValueError("SHORTENER_API_URL production harus menggunakan HTTPS")
        if self.monitor_cs_enabled:
            if not self.monitor_cs_api_base_url or not self.monitor_cs_api_key.get_secret_value():
                raise ValueError("MONITOR_CS_API_BASE_URL dan MONITOR_CS_API_KEY wajib diisi saat MONITOR_CS_ENABLED=true")
            if self.environment == "production" and not self.monitor_cs_api_base_url.startswith("https://"):
                raise ValueError("MONITOR_CS_API_BASE_URL production harus menggunakan HTTPS")
        if self.environment == "production" and not self.public_base_url.startswith("https://"):
            if not self.public_base_url.startswith(("http://localhost", "http://127.0.0.1")):
                raise ValueError("PUBLIC_BASE_URL production harus menggunakan HTTPS")
        return self

    @property
    def cors_origin_list(self) -> list[str]:
        return [origin.strip() for origin in self.cors_origins.split(",") if origin.strip()]

    @property
    def jwt_secret(self) -> str:
        return self.secret_key.get_secret_value()


@lru_cache
def get_settings() -> Settings:
    return Settings()
