# Linote Windows

Aplikasi catatan desktop Windows yang ringan, local-first, terinspirasi OneNote, dan satu keluarga dengan **Linote Android**.

## Stack Teknologi (Dikunci — Terverifikasi di Windows 11)
- **Desktop Shell & UI:** Tauri v2 + WebView2 bawaan Windows 11
- **Backend & Storage:** Rust + SQLite (`rusqlite` bundled, mode **WAL** + **FTS5**)
- **CI/CD:** GitHub Actions (`windows-latest`) — menjalankan `cargo test` otomatis sebelum build `.exe`

## Hasil Spike Terverifikasi (Lenovo 82TS, i7-1255U, 16 GB RAM, Windows 11 Build 26300)
- **Buka 10.000 blok:** `1.50 ms` (36 DOM node aktif) — target `< 1.000 ms`
- **Latensi ketik 100× (10.000 blok):** `0.00 / 0.00 ms` — target `p95 < 30 ms`
- **Render scroll & tabel 500×6 (3.000 sel):** `0.60 ms`, mulus
- **RAM:** `180,5 MB` (`0%` CPU idle) — target `< 250 MB`
- **Cold start:** `~2 detik` — target `< 2 detik`

## Struktur Repositori
- `app/` — Aplikasi utama Linote Windows (**Milestone 1**: SQLite WAL/FTS5, migrasi skema v1, transaksi atomik, autosave `600 ms`, crash recovery journal, riwayat versi & restore, Trash + tombstone, backup lokal terverifikasi `PRAGMA integrity_check`, dan 8 automated tests).
- `preview/` — Prototipe interaktif Tahap 1 yang sudah disetujui (`linote-windows-preview.html`).
- `spike/` — Benchmark SQLite WAL/FTS5 dan Tauri v2 10.000 blok.

## Menjalankan Tes Lokal (Jika Rust Terpasang)
```bash
cd app
cargo test --lib -- --nocapture
```
