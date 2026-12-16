# DarkoAI

Tanya jawab data bisnis dalam bahasa sehari-hari. Pertanyaan pengguna dijawab lewat
pembacaan data sungguhan, dan rincian angkanya selalu ditampilkan agar bisa diperiksa.

Repositori ini berisi **implementasi Rust + React**. Versi Laravel sebelumnya disimpan utuh
pada branch [`laravel`](../../tree/laravel).

## Isi repositori

```
backend/             Backend Axum + SQLx
  src/config.rs      Pembacaan konfigurasi dari environment
  src/state.rs       Connection pool, klien HTTP, search_path
  src/auth.rs        Login JWT, ekstraktor CurrentUser, hash bcrypt
  src/sessions.rs    CRUD sesi obrolan (kepemilikan ditegakkan)
  src/chat.rs        Streaming SSE + siklus tool-calling
  src/tools.rs       Tool skema/SQL dan penjaga query baca-saja
  src/admin.rs       Statistik, pengguna, peran, koneksi DB, model AI
  src/error.rs       Pemetaan error ke respons JSON
frontend/            Frontend React 19 + Vite + Tailwind
migrations/          Skema SQL untuk database aplikasi
  0001_init.sql      Tabel inti (auth, obrolan, admin)
  0002_parity.sql    Paritas penuh dengan skema Laravel (23 tabel)
```

## Prasyarat

- Rust 1.75+ (`rustup`), toolchain GNU atau MSVC
- Node.js 20+
- PostgreSQL 14+ untuk database aplikasi

## Menjalankan

1. **Siapkan database aplikasi.** Ini database terpisah dari yang dianalisis chatbot.

   ```bash
   createdb darkoai
   psql "postgres://localhost/darkoai" -f migrations/0001_init.sql
   psql "postgres://localhost/darkoai" -f migrations/0002_parity.sql
   ```

   `0002_parity.sql` bersifat idempoten, jadi aman dijalankan pada database yang sudah berisi
   data dari aplikasi Laravel. Kolom terenkripsi Laravel (kata sandi koneksi, kunci API)
   dibaca apa adanya asalkan `APP_KEY` sama; lihat bagian *Rahasia terenkripsi*.

2. **Buat akun administrator pertama.** Hash dihasilkan bcrypt; ganti nilai di bawah.

   ```bash
   # Hasilkan hash (butuh util bcrypt-cli, atau lewat psql + pgcrypto bila tersedia)
   # lalu:
   psql "postgres://localhost/darkoai" -c "
     INSERT INTO users (name, email, password, is_admin, is_super_admin)
     VALUES ('Admin', 'admin@contoh.co.id', '<hash-bcrypt>', true, true);"
   ```

3. **Konfigurasi.** Salin `.env.example` menjadi `.env` lalu isi nilainya.

   ```bash
   cp .env.example .env
   ```

   Wajib diisi: `DATABASE_URL`, `JWT_SECRET`, `AI_API_KEY`.
   Bila tabel aplikasi berada di skema khusus, isi juga `DATABASE_SCHEMA`.
   Agar kata sandi koneksi dan kunci API yang tersimpan aplikasi lama bisa dibaca, isi
   `APP_KEY` dengan nilai yang **sama persis** seperti di `.env` Laravel.

4. **Build frontend.**

   ```bash
   cd frontend
   npm install
   npm run build
   ```

5. **Jalankan server.**

   ```bash
   cargo run -p darkoai-api
   ```

   Server menyajikan `frontend/dist` pada `BIND_ADDR` (default `http://127.0.0.1:8080`).

### Pengembangan

Jalankan backend dan Vite secara terpisah; Vite mem-proxy `/api` ke port 8080.

```bash
cargo run -p darkoai-api          # terminal 1
cd frontend && npm run dev        # terminal 2 → http://localhost:5173
```

### Docker

Image produksi dibangun dengan `cargo-chef`, sehingga layer dependensi di-cache terpisah
dari kode aplikasi. Setelah dependensi pernah dibangun, perubahan kode hanya memerlukan
kompilasi crate `darkoai-api` sendiri, bukan seluruh dependensi.

```bash
docker build -t darkoai-api .
docker run --rm -p 8080:8080 --env-file .env darkoai-api
```

Frontend dibangun di dalam image pada tahap terpisah, lalu disalin ke `STATIC_DIR`
(`/app/frontend/dist`). Image berjalan sebagai pengguna non-root dan menyediakan healthcheck
pada `/api/health`.

## Kontrak API

Semua endpoint di bawah `/api`. Endpoint selain `POST /auth/login` memerlukan header
`Authorization: Bearer <token>`.

| Method | Path | Keterangan |
|---|---|---|
| GET | `/health` | Status koneksi database |
| POST | `/auth/login` | `{email, password}` → `{token, user}` |
| GET | `/auth/me` | Profil pengguna aktif |
| POST | `/chat/send` | Body `{message, chat_session_id?}` → stream SSE |
| GET | `/sessions` | Daftar sesi (`q`, `limit`, `offset`) |
| GET | `/sessions/{id}` | Sesi beserta riwayat pesan |
| PUT | `/sessions/{id}` | Ubah judul |
| DELETE | `/sessions/{id}` | Hapus sesi |
| POST | `/sessions/{id}/pin` | Sematkan/lepas sematan |
| GET | `/admin/stats` | Agregat pengguna, sesi, pesan, sumber daya |
| GET/POST | `/admin/users` | Daftar dan pembuatan pengguna |
| PUT/DELETE | `/admin/users/{id}` | Ubah dan hapus pengguna |
| POST | `/admin/users/{id}/mcp-token` | Terbitkan ulang token MCP (ditampilkan sekali) |
| GET | `/admin/roles` | Daftar peran |
| GET | `/admin/databases` | Koneksi database (tanpa kredensial) |
| GET | `/admin/models` | Model AI beserta provider |

### Alur SSE pada `POST /chat/send`

Setiap frame berbentuk `data: <json>`; penutup `data: [DONE]`.

| Frame | Arti |
|---|---|
| `{"chat_session_id": "...", "detected_language": "id"}` | Sesi dibuat atau dikonfirmasi |
| `{"chunk": "", "status": "thinking"}` | Model mulai merencanakan |
| `{"chunk": "..."}` | Potongan teks jawaban |
| `{"tool_call": {"id", "name", "arguments", "status"}}` | Tool dijalankan (`running`/`success`/`error`) |
| `{"tool_call": {...}, "result": {...}}` | Hasil tool: `tool_name`, `data`, `currency_columns`, `label`, `is_probe` |
| `{"done": true}` | Sesi ditolak karena di luar hak akses |
| `data: [DONE]` | Penutup stream |

Hasil tool disimpan pada kolom `chat_messages.tool_results`, sehingga tabel bukti tetap
tampil setelah halaman dimuat ulang.

## Uji

```powershell
powershell -ExecutionPolicy Bypass -File scripts\e2e.ps1
```

Skrip menguji autentikasi, admin, penolakan non-admin, siklus sesi obrolan (memanggil model
sungguhan), kepemilikan sesi, konkurensi, dan penyajian SPA. Butuh server berjalan dan
`AI_API_KEY` yang valid.

## Batasan keamanan

- **Query hanya-baca.** `guard_sql` menolak pernyataan selain `SELECT`/`WITH`/`EXPLAIN`/`SHOW`,
  menolak lebih dari satu pernyataan, dan memblokir kata kunci penulisan. Hasil selalu
  dibungkus `LIMIT MAX_ROWS`.
- **Kredensial tidak pernah keluar.** Daftar koneksi database tidak menyertakan password.
- **Kepemilikan sesi ditegakkan** pada setiap operasi, bukan hanya pada daftar.
- **Pesan error tidak membocorkan detail internal**; pelanggaran database dipetakan ke 400/500
  generik dan detail penuh hanya masuk log.

## Status pengerjaan

**Sudah berjalan:** autentikasi, chatbot dengan streaming dan tool-calling, riwayat sesi
(semat, ganti judul, hapus, cari), analisis ke database sumber pilihan pengguna, serta
halaman pengaturan (statistik, pengguna, peran, sumber data, model AI).

**Skema database:** paritas penuh dengan Laravel — 23 tabel, 16 foreign key, seluruh kolom
dan index. Lihat `migrations/0002_parity.sql`.

**Belum diport:** pemilih bahasa (i18n Indonesia/Inggris) dan mode gelap/terang.
Halaman SSO kedaluwarsa dan halaman 404 juga belum dibuat terpisah; frontend menampilkan
pesan error di halaman yang sama.

### Rahasia terenkripsi

Laravel menyimpan `database_connections.password`, `ssh_password`, `ssh_private_key`, dan
`ai_api_keys.api_key` sebagai ciphertext `APP_KEY` (AES-256-CBC, payload base64 berisi
`iv`, `value`, dan `mac`). Server Rust membaca format yang sama: `backend/src/crypt.rs`
memeriksa `mac` (HMAC-SHA256 atas `iv` dan `value` dalam bentuk base64), membuka AES-256-CBC,
lalu melepas pembungkusan serialisasi PHP. Kunci diambil dari `APP_KEY` yang sama seperti
Laravel, sehingga data lama langsung terpakai tanpa enkripsi ulang.

Akibatnya analisis memakai sumber data yang dipilih di menu **Database**, bukan `DATABASE_URL`:

- `database_connections` dengan `is_active = true` menjadi sumber data; kolom `schema`
  dipakai sebagai `search_path` seperti pada Laravel;
- kata sandi didekripsi saat koneksi dibentuk dan tidak pernah dikirim ke browser;
- bila belum ada koneksi aktif, sistem memakai `DATABASE_URL` agar tetap berjalan.

Driver yang didukung: PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, dan ClickHouse.
Terowongan SSH didukung memakai perintah `ssh` sistem (kunci privat di semua platform,
kata sandi lewat `sshpass` di Linux/macOS).
