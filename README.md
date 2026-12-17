# Sistem Antrian REI — Rust Monolith

Aplikasi sistem antrian untuk **Raja Emas Indonesia (REI)** yang dibangun sebagai **1 binary Rust murni** tanpa Python, tanpa Node.js, dan tanpa framework frontend terpisah.

## Tech Stack
- **Web & WebSocket:** Axum 0.8 + Tokio
- **Server-Side HTML:** Maud 0.26 (dirender langsung dari Rust)
- **Database:** PostgreSQL 17 + SQLx 0.8 (`pg_trgm`, partial index, BRIN, `pg_advisory_xact_lock`)
- **Keamanan:** Argon2 password hashing, signed `HttpOnly` cookie session (HMAC-SHA256), isolasi cabang, proteksi brute-force login, security headers (`nosniff`, `SAMEORIGIN`, `Referrer-Policy`).

## Route Utama
| Route | Akses | Fungsi |
|---|---|---|
| `/` | Publik | Portal login |
| `/kiosk` | Login | Ambil nomor antrian, auto-fill HP pelanggan, cetak struk |
| `/loket` | Login | Dashboard petugas loket (panggil, panggil ulang, mulai, selesai, lewati, jeda) + WS realtime |
| `/tv` | Login | TV Display ruang tunggu realtime + audio panggilan Web Speech API |
| `/t/{token}` | Publik | Live tracking status antrian realtime |
| `/r/{token}` | Publik | Penilaian layanan (1–5 bintang) |
| `/api/health` | Publik | Healthcheck JSON + koneksi DB |

## Menjalankan Secara Lokal
1. Salin `.env.example` ke `.env` dan isi `DATABASE_URL` serta `SECRET_KEY` (minimal 32 karakter).
2. Jalankan:
   ```bash
   cargo run --release
   ```
   Binary akan otomatis menjalankan migrasi SQLx (`migrations/`) dan seed data awal (`JKT01`, layanan `A`/`B`, `Loket 1`/`2`, `superadmin` dari `.env`, serta `staff@jkt01.local` / `staff12345`).

## Menjalankan dengan Docker Compose
```bash
docker compose up -d --build
```
Container `app` hanya dibatasi `64 MB` RAM dan `postgres` `256 MB` RAM.
