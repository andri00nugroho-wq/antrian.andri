# Sistem Antrian REI (Kiosk + TV Display + Monitor-CS)

Aplikasi sistem antrian multi-cabang untuk **Raja Emas Indonesia (REI)** dengan **Kiosk Cabang**, **Live Tracking (`/t/[token]`)**, **TV Display Realtime**, **Dashboard Loket**, **Admin Cabang**, **Superadmin**, serta integrasi **Monitor-CS v1.4**, **Direktori Karyawan REI (Rapig)**, dan **WhatsApp**.

---

## Desain Arsitektur Sistem

```mermaid
flowchart LR
    subgraph Clients["Pengguna & Perangkat Cabang"]
        K["Kiosk Cabang (/kiosk)"]
        TV["TV Display (/tv)"]
        LK["Dashboard Loket (/loket)"]
        ADM["Admin Cabang (/admin)"]
        SA["Superadmin (/superadmin)"]
        TRK["Live Tracking (/t/*, /r/*)"]
        WDG["Embed Widget (widgets/)"]
    end

    subgraph Edge["Reverse Proxy"]
        CAD["Pingap 0.16.1 (HTTP, compression, security headers)"]
    end

    subgraph App["Layanan Aplikasi"]
        FE["Frontend: Next.js 16 + React 19 (3 Replika)"]
        BE["Backend API: FastAPI + WebSocket Hub + gTTS"]
        WK["Background Worker (python -m app.worker)"]
    end

    subgraph Data["Penyimpanan & Antrian Job"]
        PG["PostgreSQL 17 (pg_trgm, BRIN, Partial Index)"]
        RD["Redis 7 (Pub/Sub WS, Streams, Cache, Rate Limit)"]
        S3["Object Storage S3 (Video TV Opsional)"]
    end

    subgraph External["Layanan Eksternal"]
        MCS["Monitor-CS API v1.4 (Counters, Events, Calls, Staff Verify)"]
        REI["REI Branch & Employee API (Rapig)"]
        WA["WhatsApp Gateway (Dial.id WABA / Tiket-Workers) + Shortener"]
    end

    K & TV & LK & ADM & SA & TRK & WDG --> CAD
    CAD -->|"/api/* & /ws/*"| BE
    CAD -->|"Halaman UI"| FE
    FE -->|"SSR / Rewrites"| BE
    BE <--> PG
    BE <--> RD
    BE -->|"Upload / Redirect Video"| S3
    WK <--> PG
    WK <--> RD
    BE <-->|"POST /calls, /start, DELETE, /staff/verify & Webhook"| MCS
    WK <-->|"GET /counters (60s) & GET /events (2.5s bila poll aktif)"| MCS
    BE & WK -->|"Daftar Cabang & Karyawan"| REI
    WK -->|"Notifikasi & Survei WA"| WA
```

### Penjelasan Alur Utama
1. **Reverse Proxy (`pingap/`)**: Pingap 0.16.1 menangani routing `/api/*`, `/ws/*`, dan `/`, kompresi (`gzip`/`brotli`/`zstd`), security headers, serta load-balancing `round_robin` ke replika frontend.
2. **Backend API (`backend/app/main.py`)**: FastAPI async dengan rate limiting berbasis Redis, autentikasi JWT (HS256) + Argon2, `pg_advisory_xact_lock` untuk penomoran tiket harian per cabang/layanan, WebSocket hub realtime (langsung publish saat `commit` ketika Redis aktif), sintesis suara TV (`gTTS`), serta observabilitas header `X-Process-Time-Ms` & log request lambat.
3. **Background Worker (`backend/app/worker.py`)**: Memproses job asinkron (Redis Streams dengan fallback PostgreSQL) untuk pengiriman pesan WhatsApp, pengingat antrian mendekat (*2-ahead*), survei kepuasan, penutupan otomatis akhir hari (`day.close`) via query global terindeks, sinkronisasi Monitor-CS, direktori staf, dan harga LM REI.
4. **PostgreSQL 17 & Redis 7**: PostgreSQL menyimpan seluruh data relasional dengan optimasi index `pg_trgm` GIN, partial index antrian aktif (`waiting`/`called`/`serving`), dan index `BRIN` pada tabel historis/log. Redis dipakai untuk pub/sub WebSocket, cache display TV (15s, invalidasi instan saat commit), antrean 10 slot unduh video TV, idempotency lock Kiosk, rate limiter, dan job stream.

---

## Tech Stack

- **Backend**: FastAPI (Python 3.12+), SQLAlchemy Async, Alembic, PostgreSQL 17, Redis 7, WebSocket realtime, gTTS (pengumuman suara TV), Argon2 & JWT (PyJWT).
- **Worker**: Background worker (`python -m app.worker` dari image `antrian-backend:local`) dengan `WorkerLeaderLock` (`pg_try_advisory_lock`) untuk pemrosesan job antrian & WhatsApp, scheduler global tiap 30 detik, sinkronisasi **Monitor-CS**, sinkronisasi **Direktori Staf**, serta harga LM REI.
- **Frontend**: Next.js 16 (App Router, `output: "standalone"`, `compress: true`), React 19, TypeScript, Tailwind CSS 4, Font Awesome, Open Sans + Nunito.
- **Widgets**: Vite + React (`widgets/`) untuk embed widget ringkasan antrian via WebSocket (`display.{branch}`).
- **Reverse Proxy**: Pingap `0.16.1` (`pingap/*.toml`, compression & security headers).
- **Orkestrasi**: Docker Compose (`compose.yaml` / `compose.ghcr.yml`).

---

## Halaman & Route Utama

| Route | Akses | Fungsi |
|---|---|---|
| `/` | Publik / Login | Portal login terpadu: tab **Username & PIN** (Monitor-CS) dan tab **Superadmin (Email)** |
| `/kiosk` | **Wajib Login** (terkunci cabang) | Kiosk pengambilan nomor antrian di cabang (`/kiosk?branch={KODE}`), auto-fill HP dari riwayat tiket lokal, cetak tiket thermal 58mm |
| `/tv` | **Wajib Login** (terkunci cabang) | Layar TV ruang tunggu (antrian aktif, audio chime + gTTS preload, video perusahaan full-cover via `CacheStorage` + 10 slot unduh, harga emas per karat & grafik LM REI) |
| `/loket` | **Wajib Login** (terkunci cabang) | Dashboard petugas loket (panggil, panggil ulang maks. 3×, mulai layanan, lewati, **Jeda/Lanjutkan** yang menyembunyikan tombol panggil, status CS Monitor & XRF event-driven) |
| `/t/[token]` | Publik (domain `TRACKING_HOSTS`) | Live tracking status antrian realtime untuk pelanggan (tetap aktif 5 menit setelah selesai/batal/terlewat) |
| `/r/[token]` | Publik (domain `TRACKING_HOSTS`) | Halaman status penilaian layanan |
| `/antrian/[token]` | Publik (domain `TRACKING_HOSTS`) | Halaman status tiket antrian realtime |
| `/admin` | **Wajib Login** (Admin Cabang) | Panel admin cabang ringkas: **Ringkasan** (`/admin`), **Tiket** (`/admin/tiket`), **Pelanggan** (`/admin/pelanggan`), **Harga Emas** (`/admin/harga`), dan **Staf** (`/admin/staf`, *read-only* dari Monitoring CS & Rapig) |
| `/superadmin` | **Wajib Login** (Superadmin) | Panel superadmin (`/superadmin`, `/harga`, `/cabang`, `/counter`, `/layanan`, `/pengguna`, `/antrian`, `/aktivitas`, `/webhooks`, `/pelanggan`, `/api`, `/pengaturan`) |

---

## Fitur & Integrasi Utama

1. **Kiosk, Live Tracking & WhatsApp**
   - Pelanggan mengambil nomor antrian di `/kiosk` dengan No. HP/WhatsApp dan nama; nomor HP pelanggan otomatis dicocokkan dari riwayat `tickets` lokal (dipercepat dengan index `pg_trgm`) serta dilindungi `Idempotency-Key` + lock Redis in-flight.
   - Mendukung cetak struk thermal 58mm, pembatalan mandiri saat menunggu, pengingat antrian mendekat (*2-ahead*), dan link tracking WhatsApp.
   - Domain khusus tracking (`TRACKING_HOSTS`, mis. `livetracking.rajaemas.cloud`) diisolasi di [frontend/proxy.ts](file:///Users/rajaemasindonesia/antrian.rei/frontend/proxy.ts) sehingga hanya melayani rute tracking (`/t/*`, `/r/*`, `/antrian/*`).
   - Link tracking tetap aktif selama **5 menit** setelah antrian selesai/dibatalkan/terlewat sebelum berubah menjadi layar *"Antrian sudah tidak aktif"*.

2. **Video TV Tanpa Konversi Server**
   - CMS Superadmin (`/superadmin/pengaturan`) mendukung **Upload Video** (MP4/WebM, termasuk AV1) dan **Plan B URL Eksternal (`https://...`)** yang otomatis diunduh 1× ke storage lokal/S3 tanpa proses konversi `ffmpeg` di server (`media-worker` telah dihapus).
   - Layar `/tv` mengunduh video ke `CacheStorage` browser melalui antrean **10 slot unduh bersamaan** di Redis (FIFO), tetap memutar video lama selama antre atau jika unduhan gagal, dan otomatis membersihkan cache video lama.

3. **Integrasi Monitor-CS (`API v1.4`) & Direktori Staf (Rapig)**
   - **Webhook & Polling**: `POST /api/webhooks/monitor-cs` (`Authorization: Bearer <MONITOR_CS_API_KEY>`, idempoten per `counter.id` & `id` event, mengabaikan `test: true`) serta polling `GET /events` jika `MONITOR_CS_POLL_ENABLED=true`.
   - **Sinkronisasi Counter**: `GET /counters` setiap 1 menit memetakan cabang, counter, dan nama **CS Monitor** di `/loket`.
   - **Sinkronisasi Panggilan ke Konsol CS**: `POST /calls`, `POST /calls/{id}/start`, dan `DELETE /calls/{id}` saat tiket dilewati/dibatalkan.
   - **Login Petugas (`POST /staff/verify`)**: Petugas masuk menggunakan **Username & PIN Monitor-CS** tanpa menyimpan PIN di mesin antrian, dan mendukung autentikasi WebSocket `counter.{id}` untuk event realtime.
   - **Direktori Cabang & Karyawan**: Menggunakan `REI_BRANCH_API_URL` serta `EMPLOYEE_API_URL` (Rapig) yang dicocokkan berdasarkan nama dan kode cabang.

4. **Keamanan, Lockout & Performa Database**
   - **Isolasi cabang**: `/kiosk`, `/tv`, dan `/loket` wajib login dan terkunci ke cabang akun masing-masing (`403 Forbidden` jika mencoba mengubah `?branch=` ke cabang lain, kecuali `superadmin`).
   - **Proteksi brute-force login**: Batas IP dilonggarkan (`300/5 menit`) untuk mendukung 140+ cabang bersamaan, sementara proteksi per akun tetap ketat (jeda 5 menit pada gagal ke-5, 10 menit pada gagal ke-8, dan blokir permanen pada gagal ke-9 hingga dibuka oleh Superadmin).
   - **Rate limiting, Cache & Security Headers**: CSP di Next.js (`next.config.ts`), `default-src 'none'` di API/WS (`pingap/plugin.toml`), `immutable` 1 tahun untuk aset statis berversi (`?v=<hash>`), settings cache TTL 30 detik + batch loader untuk scheduler global, serta optimasi index PostgreSQL (`pg_trgm`, `BRIN`, partial index).

---

## Struktur Direktori

```text
.
├── backend/            # FastAPI app, Alembic migrations, worker, dan pytest tests
├── frontend/           # Next.js 16 App Router (kiosk, tv, loket, admin, superadmin, tracking)
├── widgets/            # Vite + React queue summary widget
├── scripts/            # Utilitas operasional (backup database)
├── pingap/             # Konfigurasi reverse proxy Pingap (*.toml)
├── compose.yaml        # Docker Compose (postgres, redis, backend, worker, frontend, proxy)
├── compose.ghcr.yml    # Docker Compose menggunakan image GHCR prebuilt
└── .env.example        # Template environment variables
```

---

## Menjalankan Aplikasi (Docker Compose)

1. Siapkan file `.env` di root proyek dan isi variabel wajib (`POSTGRES_PASSWORD`, `SECRET_KEY`, `ADMIN_EMAIL`, `ADMIN_PASSWORD`, `PUBLIC_BASE_URL`, `MONITOR_CS_*`, `REI_BRANCH_API_*`, `EMPLOYEE_API_*`, `S3_*`, serta `DIAL_*` jika menggunakan WhatsApp).

   > **Catatan Testing Lokal Docker:** Comment/kosongkan `DATABASE_URL` agar memakai container `postgres` lokal, kosongkan `NEXT_PUBLIC_TRACKING_BASE_URL` dan `TRACKING_HOSTS` agar akses ke `http://localhost:<HTTP_PORT>` tidak diblokir `404` oleh `frontend/proxy.ts`, dan aktifkan `MONITOR_CS_POLL_ENABLED=true` jika ingin menerima event Monitor-CS di lokal tanpa URL HTTPS publik.

2. Jalankan seluruh layanan:

   ```bash
   docker compose up -d --build
   ```

3. Cek status health backend:

   ```bash
   curl http://localhost/api/health
   ```
   *(Sesuaikan port dengan `HTTP_PORT` di `.env` jika tidak menggunakan port `80`.)*

4. Opsional — promosikan akun admin awal menjadi `SUPERADMIN`:

   ```bash
   docker compose exec backend python -m app.manage promote-superadmin admin@antrian.dev
   ```

---

## Pengembangan & Pengujian Lokal (Tanpa Docker)

### Backend & Worker (`backend/`)
```bash
cd backend
uv sync --extra dev
.venv/bin/alembic upgrade head
.venv/bin/python -m app.bootstrap
.venv/bin/uvicorn app.main:app --reload --host 127.0.0.1 --port 8000
```

Jalankan background worker di terminal terpisah:
```bash
cd backend
.venv/bin/python -m app.worker
```

Jalankan test suite:
```bash
cd backend
.venv/bin/pytest
```

### Frontend (`frontend/`)
Pastikan `frontend/.env.local` berisi `BACKEND_API_URL=http://127.0.0.1:8000`:
```bash
cd frontend
npm install
npm run typecheck
npm run dev
```
*(Catatan: `next start` tidak digunakan karena `next.config.ts` memakai `output: "standalone"`; gunakan `npm run dev` untuk pengembangan lokal.)*
