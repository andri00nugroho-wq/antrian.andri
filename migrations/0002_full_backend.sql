ALTER TABLE branches ADD COLUMN IF NOT EXISTS gold_karat_region VARCHAR(80) NOT NULL DEFAULT 'jawa';
ALTER TABLE branches ADD COLUMN IF NOT EXISTS gold_buyback_region VARCHAR(80) NOT NULL DEFAULT 'jawa';
ALTER TABLE users ADD COLUMN IF NOT EXISTS password_change_count INTEGER NOT NULL DEFAULT 0;

DO $$
DECLARE fk_name text;
BEGIN
    FOR fk_name IN
        SELECT con.conname
        FROM pg_constraint con
        JOIN pg_class rel ON rel.oid = con.conrelid
        JOIN pg_attribute att ON att.attrelid = con.conrelid AND att.attnum = ANY(con.conkey)
        WHERE con.contype = 'f' AND rel.relname = 'tickets' AND att.attname = 'served_by'
          AND con.confrelid = 'users'::regclass
    LOOP
        EXECUTE format('ALTER TABLE tickets DROP CONSTRAINT IF EXISTS %I', fk_name);
    END LOOP;
END $$;

ALTER TABLE tickets ADD COLUMN IF NOT EXISTS message_wa TEXT;
ALTER TABLE tickets ADD COLUMN IF NOT EXISTS xrf_reference VARCHAR(160);
ALTER TABLE tickets ADD COLUMN IF NOT EXISTS xrf_result TEXT;
ALTER TABLE tickets ADD COLUMN IF NOT EXISTS transaction_outcome VARCHAR(32);

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'uq_ticket_number_daily') THEN
        ALTER TABLE tickets ADD CONSTRAINT uq_ticket_number_daily UNIQUE (branch_id, ticket_date, service_id, queue_number);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'uq_ticket_code_daily') THEN
        ALTER TABLE tickets ADD CONSTRAINT uq_ticket_code_daily UNIQUE (branch_id, ticket_date, ticket_code);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'ck_ticket_queue_number') THEN
        ALTER TABLE tickets ADD CONSTRAINT ck_ticket_queue_number CHECK (queue_number > 0);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'ck_ticket_call_count') THEN
        ALTER TABLE tickets ADD CONSTRAINT ck_ticket_call_count CHECK (call_count >= 0);
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS uq_tickets_active_counter
    ON tickets(counter_id)
    WHERE status IN ('called', 'serving') AND counter_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_tickets_branch_date_status ON tickets(branch_id, ticket_date, status);
CREATE INDEX IF NOT EXISTS ix_tickets_date_service_status ON tickets(ticket_date, service_id, status);

CREATE TABLE IF NOT EXISTS branch_settings (
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    key VARCHAR(80) NOT NULL,
    value JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (branch_id, key)
);

CREATE TABLE IF NOT EXISTS settings (
    key VARCHAR(80) PRIMARY KEY,
    value JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS media_assets (
    filename VARCHAR(48) PRIMARY KEY,
    branch_id UUID REFERENCES branches(id) ON DELETE CASCADE,
    uploaded_by UUID,
    content_type VARCHAR(32) NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    transcode_status VARCHAR(16) NOT NULL DEFAULT 'ready',
    playback_filename VARCHAR(48),
    transcode_error VARCHAR(500)
);
CREATE INDEX IF NOT EXISTS ix_media_assets_branch_id ON media_assets(branch_id);

CREATE TABLE IF NOT EXISTS activity_logs (
    id UUID PRIMARY KEY,
    branch_id UUID REFERENCES branches(id) ON DELETE SET NULL,
    actor_id UUID,
    actor_name VARCHAR(120) NOT NULL,
    actor_email VARCHAR(255),
    actor_role VARCHAR(24),
    action VARCHAR(80) NOT NULL,
    entity_type VARCHAR(60) NOT NULL,
    entity_id VARCHAR(160),
    summary TEXT NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS ix_activity_logs_branch_id ON activity_logs(branch_id);
CREATE INDEX IF NOT EXISTS ix_activity_logs_actor_id ON activity_logs(actor_id);
CREATE INDEX IF NOT EXISTS ix_activity_logs_action ON activity_logs(action);
CREATE INDEX IF NOT EXISTS ix_activity_logs_entity_id ON activity_logs(entity_id);
CREATE INDEX IF NOT EXISTS ix_activity_logs_created_at ON activity_logs(created_at);
CREATE INDEX IF NOT EXISTS ix_activity_logs_branch_created ON activity_logs(branch_id, created_at);
CREATE INDEX IF NOT EXISTS ix_activity_logs_actor_created ON activity_logs(actor_id, created_at);
CREATE INDEX IF NOT EXISTS ix_activity_logs_entity ON activity_logs(entity_type, entity_id);

CREATE TABLE IF NOT EXISTS wa_messages (
    id UUID PRIMARY KEY,
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE RESTRICT,
    ticket_id UUID REFERENCES tickets(id) ON DELETE SET NULL,
    direction VARCHAR(16) NOT NULL,
    kind VARCHAR(40) NOT NULL,
    delivery_status VARCHAR(16) NOT NULL DEFAULT 'pending',
    provider_message_id VARCHAR(160),
    dedupe_key VARCHAR(180),
    payload JSONB,
    error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    sent_at TIMESTAMPTZ,
    CONSTRAINT uq_wa_message_dedupe_branch UNIQUE (branch_id, dedupe_key)
);
CREATE INDEX IF NOT EXISTS ix_wa_messages_branch_id ON wa_messages(branch_id);
CREATE INDEX IF NOT EXISTS ix_wa_messages_ticket_id ON wa_messages(ticket_id);
CREATE INDEX IF NOT EXISTS ix_wa_messages_provider_message_id ON wa_messages(provider_message_id);

CREATE TABLE IF NOT EXISTS jobs (
    id UUID PRIMARY KEY,
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE RESTRICT,
    job_type VARCHAR(60) NOT NULL,
    payload JSONB NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    available_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    unique_key VARCHAR(180),
    last_error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    CONSTRAINT uq_job_unique_branch UNIQUE (branch_id, unique_key)
);
CREATE INDEX IF NOT EXISTS ix_jobs_branch_id ON jobs(branch_id);
CREATE INDEX IF NOT EXISTS ix_jobs_status ON jobs(status);
CREATE INDEX IF NOT EXISTS ix_jobs_available_at ON jobs(available_at);

CREATE TABLE IF NOT EXISTS webhook_events (
    id UUID PRIMARY KEY,
    branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE RESTRICT,
    provider_event_id VARCHAR(180) NOT NULL,
    event_type VARCHAR(60) NOT NULL,
    payload JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_webhook_event_branch UNIQUE (branch_id, provider_event_id)
);
CREATE INDEX IF NOT EXISTS ix_webhook_events_branch_id ON webhook_events(branch_id);

CREATE TABLE IF NOT EXISTS gold_price_snapshots (
    id UUID PRIMARY KEY,
    price_date DATE NOT NULL UNIQUE,
    source_updated_at TIMESTAMPTZ,
    payload JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
