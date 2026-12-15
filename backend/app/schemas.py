import uuid
from datetime import date, datetime
from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, EmailStr, Field, field_validator

from .models import JobStatus, TicketStatus, UserRole


class ORMModel(BaseModel):
    model_config = ConfigDict(from_attributes=True)


class LoginRequest(BaseModel):
    email: EmailStr
    password: str = Field(min_length=1, max_length=200)


class StaffLoginRequest(BaseModel):
    username: str = Field(min_length=1, max_length=255)
    pin: str = Field(min_length=1, max_length=64)
    branch: str | None = Field(default=None, min_length=2, max_length=40)


class TokenResponse(BaseModel):
    access_token: str
    token_type: str = "bearer"
    user: "UserRead"


class BranchIdentity(ORMModel):
    id: uuid.UUID
    code: str
    name: str
    active: bool


class PublicBranchRead(BranchIdentity):
    address: str | None = None
    city: str | None = None
    province: str | None = None
    hours: str | None = None
    map_link: str | None = None
    latitude: float | None = None
    longitude: float | None = None


class BranchRead(BranchIdentity):
    gold_karat_region: str
    gold_buyback_region: str
    created_at: datetime


class BranchCreate(BaseModel):
    code: str = Field(min_length=2, max_length=24, pattern=r"^[A-Z0-9][A-Z0-9_-]+$")
    name: str = Field(min_length=2, max_length=120)
    gold_karat_region: str = Field(default="jawa", min_length=2, max_length=80)
    gold_buyback_region: str = Field(default="jawa", min_length=2, max_length=80)
    active: bool = True


class BranchUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=2, max_length=120)
    gold_karat_region: str | None = Field(default=None, min_length=2, max_length=80)
    gold_buyback_region: str | None = Field(default=None, min_length=2, max_length=80)
    active: bool | None = None


class BranchWhatsAppUpdate(BaseModel):
    enabled: bool
    api_base_url: str = Field(min_length=8, max_length=500)
    auth_token: str | None = Field(default=None, max_length=1000)
    wa_number: str = Field(max_length=32)
    phone_number_id: str = Field(max_length=160)
    webhook_secret: str | None = Field(default=None, max_length=1000)


class BranchListResponse(BaseModel):
    items: list[BranchRead]


class ReiBranchRead(BaseModel):
    source_id: str = Field(min_length=1, max_length=160)
    code: str
    name: str
    local_branch_id: uuid.UUID | None = None
    linked: bool = False


class ReiBranchListResponse(BaseModel):
    items: list[ReiBranchRead]


class BranchTrafficSummaryRead(BaseModel):
    branch_id: uuid.UUID
    branch_code: str
    branch_name: str
    active: bool
    waiting_count: int
    called_count: int
    serving_count: int
    completed_count: int
    skipped_count: int
    cancelled_count: int
    total_today: int
    active_queue_count: int
    avg_wait_minutes: float | None = None


class BranchTrafficServiceRead(BaseModel):
    service_id: uuid.UUID
    service_code: str
    service_name: str
    waiting_count: int
    called_count: int
    serving_count: int
    completed_count: int
    total_today: int


class BranchTrafficTicketRead(BaseModel):
    id: uuid.UUID
    ticket_code: str
    customer_name: str | None = None
    phone: str | None = None
    status: TicketStatus
    service_code: str
    service_name: str
    counter_name: str | None = None
    call_count: int
    queued_at: datetime
    called_at: datetime | None = None
    started_at: datetime | None = None


class BranchTrafficDetailRead(BaseModel):
    summary: BranchTrafficSummaryRead
    services: list[BranchTrafficServiceRead]
    active_tickets: list[BranchTrafficTicketRead]


class SuperadminDashboardRead(BaseModel):
    branches: int
    active_branches: int
    branch_admins: int
    staff: int
    tickets_today: int
    pending_jobs: int
    busiest_branches: list[BranchTrafficSummaryRead] = Field(default_factory=list)


class MediaUploadRead(BaseModel):
    url: str
    filename: str
    content_type: str
    size_bytes: int


class UserRead(ORMModel):
    id: uuid.UUID
    branch_id: uuid.UUID | None
    name: str
    email: str
    role: UserRole
    counter_id: uuid.UUID | None
    active: bool
    password_change_count: int = 0
    login_locked_until: datetime | None = None
    login_blocked: bool = False
    branch: BranchIdentity | None = None


class ChangePasswordRequest(BaseModel):
    current_password: str = Field(min_length=1, max_length=200)
    new_password: str = Field(min_length=8, max_length=200)


class UserCreate(BaseModel):
    name: str = Field(min_length=2, max_length=120)
    email: EmailStr
    password: str = Field(min_length=10, max_length=200)
    role: UserRole = UserRole.STAFF
    branch_id: uuid.UUID | None = None
    counter_id: uuid.UUID | None = None
    active: bool = True


class UserUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=2, max_length=120)
    password: str | None = Field(default=None, min_length=10, max_length=200)
    role: UserRole | None = None
    branch_id: uuid.UUID | None = None
    counter_id: uuid.UUID | None = None
    active: bool | None = None


class BranchAdminCreate(BaseModel):
    name: str = Field(min_length=2, max_length=120)
    email: EmailStr
    password: str = Field(min_length=10, max_length=200)
    active: bool = True


class BranchOnboardingCreate(BaseModel):
    branch: BranchCreate
    admin: BranchAdminCreate


class BranchOnboardingRead(BaseModel):
    branch: BranchRead
    user: UserRead
    branch_created: bool


class ServiceRead(ORMModel):
    id: uuid.UUID
    branch_id: uuid.UUID
    code: str
    name: str
    avg_duration_minutes: int
    active: bool
    sort_order: int


class ServiceCreate(BaseModel):
    code: str = Field(min_length=1, max_length=8, pattern=r"^[A-Z0-9]+$")
    name: str = Field(min_length=2, max_length=120)
    avg_duration_minutes: int = Field(default=10, ge=1, le=240)
    active: bool = True
    sort_order: int = 0


class SuperadminServiceBatchCreate(ServiceCreate):
    apply_all: bool = False
    branch_ids: list[uuid.UUID] = Field(default_factory=list)


class SuperadminServiceBatchResult(BaseModel):
    created: list[ServiceRead]
    skipped_branches: list[str]


class ServiceUpdate(BaseModel):
    code: str | None = Field(default=None, min_length=1, max_length=8, pattern=r"^[A-Z0-9]+$")
    name: str | None = Field(default=None, min_length=2, max_length=120)
    avg_duration_minutes: int | None = Field(default=None, ge=1, le=240)
    active: bool | None = None
    sort_order: int | None = None


class CounterRead(ORMModel):
    id: uuid.UUID
    branch_id: uuid.UUID
    name: str
    service_id: uuid.UUID | None
    active: bool
    service: ServiceRead | None = None


class CounterCreate(BaseModel):
    name: str = Field(min_length=2, max_length=80)
    service_id: uuid.UUID | None = None
    active: bool = True


class CounterUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=2, max_length=80)
    service_id: uuid.UUID | None = None
    active: bool | None = None


class QrRead(BaseModel):
    token: str
    qr_payload: str
    expires_at: datetime
    kiosk_id: str
    branch: BranchIdentity


class KioskTicketCreate(BaseModel):
    service_id: uuid.UUID
    customer_name: str | None = Field(default=None, max_length=120)
    phone: str | None = Field(default=None, max_length=32)

    @field_validator("customer_name", "phone", mode="before")
    @classmethod
    def clean_optional_text(cls, value: object) -> str | None:
        if value is None:
            return None
        text = str(value).strip()
        return text or None


class KioskTicketReceipt(BaseModel):
    ticket_code: str
    service_name: str
    branch_name: str
    queued_at: datetime
    token: str
    customer_name: str | None = None
    phone: str | None = None


class TicketRead(ORMModel):
    id: uuid.UUID
    branch_id: uuid.UUID
    ticket_date: date
    service_id: uuid.UUID
    queue_number: int
    ticket_code: str
    customer_name: str | None
    phone: str | None
    token: str
    status: TicketStatus
    counter_id: uuid.UUID | None
    served_by: uuid.UUID | None
    call_count: int
    queued_at: datetime
    called_at: datetime | None
    started_at: datetime | None
    completed_at: datetime | None
    cancelled_at: datetime | None
    xrf_reference: str | None
    xrf_result: str | None
    transaction_outcome: str | None = None
    satisfaction_rating: int | None
    satisfaction_comment: str | None
    service: ServiceRead
    counter: CounterRead | None = None


class TicketDetail(TicketRead):
    position: int = 0
    estimate_minutes: int = 0
    waiting_count: int = 0
    branch_name: str | None = None
    current_serving_code: str | None = None


class BackupTicketCreate(BaseModel):
    service_id: uuid.UUID
    customer_name: str | None = Field(default=None, max_length=120)
    phone: str | None = Field(default=None, max_length=32)

    @field_validator("customer_name", "phone", mode="before")
    @classmethod
    def clean_optional_text(cls, value: object) -> str | None:
        if value is None:
            return None
        text = str(value).strip()
        return text or None


class TicketAdminRead(TicketRead):
    created_at: datetime


class CrmTicketStatusRead(BaseModel):
    enabled: bool
    can_finish: bool
    status: str
    visit_status: str | None = None
    visit_outcome: str | None = None
    suggested_outcome: str | None = None
    message: str = ""


class DisplayCalled(BaseModel):
    id: uuid.UUID
    ticket_code: str
    service_code: str
    service_name: str
    counter_name: str | None
    called_at: datetime | None
    call_count: int


class DisplayNext(BaseModel):
    ticket_code: str
    service_code: str
    service_name: str
    queue_number: int


class DisplayServing(BaseModel):
    id: uuid.UUID
    ticket_code: str
    service_code: str
    service_name: str
    counter_name: str | None
    started_at: datetime


class TvVideoConfig(BaseModel):
    enabled: bool = False
    url: str = ""
    title: str = ""


class TvVideoPlaybackLeaseRequest(BaseModel):
    client_id: uuid.UUID
    action: Literal["acquire", "release"] = "acquire"


class TvVideoPlaybackLeaseRead(BaseModel):
    granted: bool
    position: int = 0


class GoldPriceRow(BaseModel):
    model_config = ConfigDict(extra="allow")

    produk: str
    harga: int
    harga_format: str | None = None
    kadar: str | None = None
    karat: str | None = None


class GoldPriceRegion(BaseModel):
    id: str
    nama: str
    harga: list[GoldPriceRow]


class GoldPriceTable(BaseModel):
    judul: str
    kolom: list[str]
    wilayah: list[GoldPriceRegion]


class GoldPriceRead(BaseModel):
    diperbarui: datetime | None = None
    sumber: str | None = None
    mata_uang: str = "IDR"
    satuan: str = "gram"
    tabel: dict[str, GoldPriceTable]


class GoldPriceHistoryPoint(BaseModel):
    date: date
    jual: int
    beli: int


class LmReiPriceItem(BaseModel):
    code: str
    name: str
    weight_grams: float
    price: int
    price_format: str


class LmReiPriceListRead(BaseModel):
    source: str
    updated_at: datetime
    items: list[LmReiPriceItem] = Field(default_factory=list)


class DisplayRead(BaseModel):
    branch: BranchIdentity
    called: list[DisplayCalled]
    serving: list[DisplayServing]
    next: list[DisplayNext]
    services: list[ServiceRead]
    tv_video: TvVideoConfig
    gold_prices: GoldPriceRead | None = None
    gold_price_history: list[GoldPriceHistoryPoint] = Field(default_factory=list)
    lm_rei_prices: LmReiPriceListRead | None = None
    server_time: datetime


class CounterDashboard(BaseModel):
    counter: CounterRead
    active_ticket: TicketRead | None
    waiting: list[TicketRead]
    paused: bool = False
    monitor_cs_staff_name: str | None = None


class CounterPauseRequest(BaseModel):
    paused: bool


class CounterPauseResponse(BaseModel):
    counter_id: uuid.UUID
    paused: bool
    message: str


class ActionResponse(BaseModel):
    ticket: TicketRead
    message: str


class DailyReportItem(BaseModel):
    service_id: uuid.UUID
    service_code: str
    service_name: str
    total: int
    waiting: int
    called: int
    serving: int
    completed: int
    skipped: int
    cancelled: int
    average_duration_minutes: float


class DailyReport(BaseModel):
    date: date
    items: list[DailyReportItem]
    totals: dict[str, int | float]


class BusyHourItem(BaseModel):
    hour: int
    count: int


class BusyHoursReport(BaseModel):
    date: date
    items: list[BusyHourItem]


class DashboardRead(BaseModel):
    branch: BranchIdentity
    daily: DailyReport
    busy_hours: BusyHoursReport
    active_waiting: int
    active_serving: int
    pending_jobs: int


class SettingItem(BaseModel):
    key: str
    value: Any


class SettingsUpdate(BaseModel):
    settings: dict[str, Any]


class JobRead(ORMModel):
    id: uuid.UUID
    branch_id: uuid.UUID
    job_type: str
    payload: dict[str, Any]
    status: JobStatus
    attempts: int
    max_attempts: int
    available_at: datetime
    unique_key: str | None
    last_error: str | None
    created_at: datetime
    started_at: datetime | None
    completed_at: datetime | None


class JobListResponse(BaseModel):
    items: list[JobRead]
    total: int


class WebSocketTicketRequest(BaseModel):
    channel: str = Field(min_length=1, max_length=180)


class WebSocketTicketResponse(BaseModel):
    ticket: str
    expires_in: int


class SurveyCreate(BaseModel):
    rating: int = Field(ge=1, le=5)
    comment: str | None = Field(default=None, max_length=1000)


class TicketRatingInfoRead(BaseModel):
    ticket_code: str
    status: TicketStatus
    branch_name: str
    service_name: str
    counter_name: str | None = None
    staff_name: str | None = None
    completed_at: datetime | None = None
    satisfaction_rating: int | None = None
    satisfaction_comment: str | None = None


class FinishTicketRequest(BaseModel):
    transaction_outcome: Literal["transacted", "no_transaction"] = "transacted"


class SkipTicketRequest(BaseModel):
    reason: str | None = Field(default=None, max_length=500)


class XrfUpdate(BaseModel):
    xrf_reference: str | None = Field(default=None, max_length=160)
    xrf_result: str | None = Field(default=None, max_length=5000)


class TicketListResponse(BaseModel):
    items: list[TicketAdminRead]
    total: int


class GlobalTicketRead(TicketAdminRead):
    branch: BranchIdentity


class GlobalTicketListResponse(BaseModel):
    items: list[GlobalTicketRead]
    total: int


class BulkDeleteTicketsRequest(BaseModel):
    ticket_ids: list[uuid.UUID] = []
    delete_all: bool = False
    branch_id: uuid.UUID | None = None
    ticket_date: date | None = None
    status: TicketStatus | None = None
    service_id: uuid.UUID | None = None
    service_code: str | None = Field(default=None, min_length=1, max_length=8)
    search: str | None = Field(default=None, max_length=120)


class CustomerDeleteKey(BaseModel):
    branch_id: uuid.UUID
    phone: str | None = None
    customer_name: str | None = None


class BulkDeleteCustomersRequest(BaseModel):
    customers: list[CustomerDeleteKey] = []
    delete_all: bool = False
    branch_id: uuid.UUID | None = None
    search: str | None = Field(default=None, max_length=120)
    transaction_outcome: str | None = None


class BulkDeleteTicketsResponse(BaseModel):
    deleted_count: int


class ActivityLogRead(ORMModel):
    model_config = ConfigDict(from_attributes=True, populate_by_name=True)

    id: uuid.UUID
    branch_id: uuid.UUID | None
    branch: BranchIdentity | None = None
    actor_id: uuid.UUID | None
    actor_name: str
    actor_email: str | None
    actor_role: UserRole | None
    action: str
    entity_type: str
    entity_id: str | None
    summary: str
    metadata_: dict[str, Any] = Field(
        default_factory=dict, validation_alias="metadata_", serialization_alias="metadata"
    )
    created_at: datetime


class ActivityLogListResponse(BaseModel):
    items: list[ActivityLogRead]
    total: int


class DialIdWebhookEventRead(BaseModel):
    id: uuid.UUID
    event_type: str
    provider_event_id: str
    created_at: datetime
    message_id: str | None = None
    customer_phone: str | None = None
    content: str | None = None


class DialIdWebhookEventListResponse(BaseModel):
    items: list[DialIdWebhookEventRead]
    total: int
    limit: int
    offset: int


class GlobalTicketDetail(GlobalTicketRead):
    activities: list[ActivityLogRead] = []


class CustomerRecordRead(BaseModel):
    branch_id: uuid.UUID
    branch_code: str
    branch_name: str
    customer_name: str | None = None
    phone: str | None = None
    total_visits: int
    completed_visits: int
    transacted_count: int
    no_transaction_count: int
    last_visit_at: datetime
    last_ticket_code: str | None = None
    last_service_name: str | None = None
    last_status: TicketStatus
    last_transaction_outcome: str | None = None
    last_xrf_result: str | None = None
    last_rating: int | None = None
    last_rating_comment: str | None = None


class CustomerListResponse(BaseModel):
    total: int
    limit: int
    offset: int
    items: list[CustomerRecordRead]


class CustomerApiConfigRead(BaseModel):
    enabled: bool
    has_api_key: bool
    api_key_masked: str | None = None
    api_key_label: str
    notes: str
    endpoint_path: str
    staff_endpoint_path: str = "/api/external/staff"
    staff_sheet_url: str = ""
    rate_limit_per_minute: int = 60
    daily_quota: int = 5000
    max_limit_per_request: int = 100
    max_response_kb: int = 512
    allowed_ips: str = ""
    daily_requests_used: int = 0
    daily_bytes_used: int = 0
    updated_at: datetime | None = None
    last_used_at: datetime | None = None
    plain_api_key: str | None = None


class CustomerApiConfigUpdate(BaseModel):
    enabled: bool = False
    api_key_label: str = Field(default="Integrasi Eksternal", max_length=120)
    notes: str = Field(default="", max_length=500)
    staff_sheet_url: str | None = Field(default=None, max_length=500)
    rate_limit_per_minute: int = Field(default=60, ge=1, le=10000)
    daily_quota: int = Field(default=5000, ge=0, le=1000000)
    max_limit_per_request: int = Field(default=100, ge=1, le=500)
    max_response_kb: int = Field(default=512, ge=32, le=10240)
    allowed_ips: str = Field(default="", max_length=500)
    api_key: str | None = Field(default=None, max_length=200)
    generate_new_key: bool = False
    clear_key: bool = False


class StaffDirectoryEntryRead(BaseModel):
    nip: str
    name: str
    branch_label: str
    company: str
    sub_division: str
    position: str
    employment_status: str
    phone: str
    email: str


class StaffDirectoryListResponse(BaseModel):
    total: int
    limit: int
    offset: int
    source: str = "postgres"
    synced_at: datetime | None = None
    items: list[StaffDirectoryEntryRead]


class StaffDirectorySyncResponse(BaseModel):
    total: int
    created: int
    updated: int
    deleted: int
    synced_at: datetime


class BranchStaffSyncResponse(BaseModel):
    branch_id: uuid.UUID
    branch_code: str
    branch_name: str
    created_count: int
    skipped_count: int
    matched_branch_labels: list[str]
    default_password: str


class SuperadminWaKindCount(BaseModel):
    kind: str
    total: int
    sent: int
    failed: int


class SuperadminWaBranchUsage(BaseModel):
    branch_id: uuid.UUID
    branch_code: str
    branch_name: str
    active: bool
    direct_configured: bool
    effective_wa_number: str
    effective_phone_number_id: str
    using_central_fallback: bool
    wa_tickets: int
    wa_sessions: int
    outbound_total: int
    outbound_sent: int
    outbound_failed: int
    inbound_total: int


class SuperadminWaOverviewResponse(BaseModel):
    server_enabled: bool
    server_api_base_url: str
    server_wa_number: str
    server_phone_number_id: str
    total_wa_tickets: int
    total_wa_sessions: int
    total_outbound: int
    total_inbound: int
    outbound_sent: int
    outbound_pending: int
    outbound_failed: int
    by_kind: list[SuperadminWaKindCount]
    branches: list[SuperadminWaBranchUsage]


class SuperadminWaTemplatesRead(BaseModel):
    branch_id: uuid.UUID | None = None
    is_branch_override: bool = False
    templates: dict[str, str]
    defaults: dict[str, str]
    meta_templates: dict[str, str] = {}


class SuperadminWaTemplatesUpdate(BaseModel):
    branch_id: uuid.UUID | None = None
    templates: dict[str, str] | None = None
    meta_templates: dict[str, str] | None = None
    reset_to_default: bool = False


class SuperadminTvVideoRead(BaseModel):
    branch_id: uuid.UUID | None = None
    is_branch_override: bool = False
    enabled: bool = False
    url: str = ""
    title: str = "Informasi Raja Emas Indonesia"


class SuperadminTvVideoUpdate(BaseModel):
    branch_id: uuid.UUID | None = None
    enabled: bool = False
    url: str = ""
    title: str = "Informasi Raja Emas Indonesia"
    reset_to_default: bool = False


class SuperadminQueueAutomationRead(BaseModel):
    branch_id: uuid.UUID | None = None
    is_branch_override: bool = False
    reminder_enabled: bool = True
    reminder_threshold: int = 3
    qr_ttl_seconds: int = 300
    session_ttl_seconds: int = 600


class SuperadminQueueAutomationUpdate(BaseModel):
    branch_id: uuid.UUID | None = None
    reminder_enabled: bool = True
    reminder_threshold: int = 3
    qr_ttl_seconds: int = 300
    session_ttl_seconds: int = 600
    reset_to_default: bool = False


class HealthRead(BaseModel):
    status: Literal["ok", "degraded"]
    app: str
    version: str
    database: Literal["ok", "error"]
    redis: Literal["ok", "unavailable"]


class CrmCustomerRead(ORMModel):
    id: uuid.UUID
    crm_id: int
    name: str
    phone: str | None = None
    email: str | None = None
    gender: str | None = None
    religion: str | None = None
    birth_date: date | None = None
    is_google_maps_reviewed: bool = False
    crm_created_at: datetime | None = None
    synced_at: datetime


class CrmCustomerSyncStatusRead(BaseModel):
    enabled: bool = False
    configured: bool = False
    interval_seconds: int = 300
    backfill_done: bool = False
    last_synced_crm_id: int = 0
    last_synced_at: datetime | None = None
    total_remote: int | None = None
    last_error: str | None = None


class CrmCustomerListResponse(BaseModel):
    total: int
    items: list[CrmCustomerRead]
    sync_status: CrmCustomerSyncStatusRead


TokenResponse.model_rebuild()
