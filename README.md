# Linote Windows

Aplikasi catatan desktop Windows yang terinspirasi OneNote, lebih minimalis dan ringan, local-first, serta satu keluarga dengan Linote Android.

## Mesin Uji Target (Terverifikasi dari DxDiag)
- **Perangkat:** LENOVO 82TS
- **OS:** Windows 11 Home Single Language 64-bit (10.0, Build 26300)
- **CPU:** 12th Gen Intel Core i7-1255U (12 CPUs, ~1.7 GHz)
- **RAM:** 16 GB (16384 MB)
- **GPU:** Intel Iris Xe Graphics (DirectX 12, WDDM 3.2)

## Tahap 2 — Cara Uji Spike di Windows & GitHub Actions
1. Ekstrak folder ini lalu push ke repositori `https://github.com/adirawr/linote-windows`:
   ```bash
   git init
   git branch -M main
   git add .
   git commit -m "Tahap 1 preview + Tahap 2 Tauri v2 & SQLite spike"
   git remote add origin https://github.com/adirawr/linote-windows.git
   git push -u origin main
   ```
2. Buka tab **Actions** di GitHub → workflow `Spike Windows Build (Tauri v2)` otomatis menjalankan benchmark SQLite di Windows runner dan menghasilkan artifact `linote-spike-windows-x64` (`linote-spike.exe`).
3. Jalankan `linote-spike.exe` di Lenovo i7-1255U kamu, lalu catat:
   - **Cold start** (waktu dari klik ganda hingga jendela tampil — target < 2 detik)
   - **RAM idle** di Task Manager (`Linote Spike` + proses WebView2 miliknya — target < 250 MB)
   - **Buka 10.000 blok**, **Tabel 500×6**, dan **Latensi ketik p95** (target < 30 ms).
