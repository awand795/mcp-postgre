# DarkoAI

Ruang analisis data: pertanyaan bahasa alami dijawab lewat query SQL yang benar-benar
dijalankan, dengan jejak skema dan bukti baris yang bisa diperiksa.

Repositori ini berisi **implementasi Rust + React**. Versi Laravel sebelumnya disimpan utuh
pada branch [`laravel`](../../tree/laravel).

## Isi repositori

```
crates/api/          Backend Axum + SQLx
  src/config.rs      Pembacaan konfigurasi dari environment
  src/state.rs       Connection pool, klien HTTP, search_path
  src/auth.rs        Login JWT, ekstraktor CurrentUser, hash bcrypt
  src/sessions.rs    CRUD sesi obrolan (kepemilikan ditegakkan)
  src/chat.rs        Streaming SSE + siklus tool-calling
  src/tools.rs       Tool skema/SQL dan penjaga query baca-saja
  src/admin.rs       Statistik, pengguna, peran, koneksi DB, model AI
  src/error.rs       Pemetaan error ke respons JSON
web/                 Frontend React 19 + Vite + Tailwind
migrations/          Skema SQL untuk database aplikasi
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
   ```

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

4. **Build frontend.**

   ```bash
   cd web
   npm install
   npm run build
   ```

5. **Jalankan server.**

   ```bash
   cargo run -p darkoai-api
   ```

   Server menyajikan `web/dist` pada `BIND_ADDR` (default `http://127.0.0.1:8080`).

### Pengembangan

Jalankan backend dan Vite secara terpisah; Vite mem-proxy `/api` ke port 8080.

```bash
cargo run -p darkoai-api          # terminal 1
cd web && npm run dev             # terminal 2 → http://localhost:5173
```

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

Sudah berjalan: autentikasi, chatbot dengan streaming dan tool-calling, riwayat sesi, serta
admin baca-saja (statistik, pengguna, peran, koneksi DB, model AI).

Belum diport: editor izin tabel per peran, CRUD koneksi database dengan SSH tunnel, manajemen
kunci API AI, ekspor/impor Excel, dan halaman panduan.
