CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE IF NOT EXISTS branches (
    id UUID PRIMARY KEY,
    code VARCHAR(24) NOT NULL UNIQUE,
    name VARCHAR(120) NOT NULL,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    region VARCHAR(32) NOT NULL DEFAULT 'jawa',
    province VARCHAR(80) NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS services (
    id UUID PRIMARY KEY,
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE RESTRICT,
    code VARCHAR(8) NOT NULL,
    name VARCHAR(120) NOT NULL,
    avg_duration_minutes INTEGER NOT NULL DEFAULT 10 CHECK (avg_duration_minutes > 0),
    active BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_service_code_branch UNIQUE (branch_id, code)
);

CREATE INDEX IF NOT EXISTS ix_services_branch_id ON services(branch_id);

CREATE TABLE IF NOT EXISTS counters (
    id UUID PRIMARY KEY,
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE RESTRICT,
    name VARCHAR(80) NOT NULL,
    service_id UUID REFERENCES services(id) ON DELETE SET NULL,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    paused BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_counter_name_branch UNIQUE (branch_id, name)
);

CREATE INDEX IF NOT EXISTS ix_counters_branch_id ON counters(branch_id);

CREATE TABLE IF NOT EXISTS users (
    id UUID PRIMARY KEY,
    branch_id UUID REFERENCES branches(id) ON DELETE RESTRICT,
    name VARCHAR(120) NOT NULL,
    email VARCHAR(255) NOT NULL UNIQUE,
    password_hash VARCHAR(255) NOT NULL,
    role VARCHAR(24) NOT NULL CHECK (role IN ('superadmin', 'admin', 'staff')),
    counter_id UUID REFERENCES counters(id) ON DELETE SET NULL,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    login_failed_attempts INTEGER NOT NULL DEFAULT 0,
    login_locked_until TIMESTAMPTZ,
    login_blocked BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS ix_users_branch_id ON users(branch_id);

CREATE TABLE IF NOT EXISTS tickets (
    id UUID PRIMARY KEY,
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE RESTRICT,
    ticket_date DATE NOT NULL DEFAULT CURRENT_DATE,
    service_id UUID NOT NULL REFERENCES services(id) ON DELETE RESTRICT,
    queue_number INTEGER NOT NULL,
    ticket_code VARCHAR(24) NOT NULL,
    customer_name VARCHAR(120),
    phone VARCHAR(32),
    token VARCHAR(80) NOT NULL UNIQUE,
    status VARCHAR(24) NOT NULL DEFAULT 'waiting'
        CHECK (status IN ('waiting', 'called', 'serving', 'completed', 'skipped', 'cancelled')),
    counter_id UUID REFERENCES counters(id) ON DELETE SET NULL,
    served_by UUID REFERENCES users(id) ON DELETE SET NULL,
    call_count INTEGER NOT NULL DEFAULT 0,
    queued_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    called_at TIMESTAMPTZ,
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    cancelled_at TIMESTAMPTZ,
    satisfaction_rating INTEGER CHECK (satisfaction_rating BETWEEN 1 AND 5),
    satisfaction_comment TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS ix_tickets_active_queue
    ON tickets(branch_id, ticket_date, status, queue_number)
    WHERE status IN ('waiting', 'called', 'serving');

CREATE INDEX IF NOT EXISTS ix_tickets_phone_trgm
    ON tickets USING GIN (phone gin_trgm_ops);

CREATE INDEX IF NOT EXISTS ix_tickets_customer_name_trgm
    ON tickets USING GIN (customer_name gin_trgm_ops);

CREATE INDEX IF NOT EXISTS ix_tickets_created_at_brin
    ON tickets USING BRIN (created_at);
