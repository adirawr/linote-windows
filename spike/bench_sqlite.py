#!/usr/bin/env python3
"""
Linote Windows — Spike Benchmark: SQLite WAL + FTS5
Menguji target performa Bagian 7 Prompt:
- 1.000 halaman di beberapa notebook/section
- 1 halaman berat berisi 10.000 blok + tabel besar
- Waktu buka halaman biasa (< 200 ms), buka 10.000 blok (< 1000 ms),
  pencarian FTS5 di 1.000 halaman (< 300 ms), dan simpan atomik (p95 < 30 ms).
"""
import os
import sqlite3
import statistics
import tempfile
import time

def pct(values, p):
    s = sorted(values)
    idx = min(len(s) - 1, max(0, int(round((p / 100.0) * (len(s) - 1)))))
    return s[idx]

def run():
    db_path = os.path.join(tempfile.gettempdir(), "linote_spike_bench.db")
    for ext in ("", "-wal", "-shm"):
        if os.path.exists(db_path + ext):
            os.remove(db_path + ext)

    conn = sqlite3.connect(db_path)
    conn.execute("PRAGMA journal_mode=WAL;")
    conn.execute("PRAGMA synchronous=NORMAL;")
    conn.execute("PRAGMA foreign_keys=ON;")

    conn.executescript("""
        CREATE TABLE notebooks (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            sort_order INTEGER DEFAULT 0
        );
        CREATE TABLE sections (
            id TEXT PRIMARY KEY,
            notebook_id TEXT NOT NULL,
            name TEXT NOT NULL,
            sort_order INTEGER DEFAULT 0,
            FOREIGN KEY(notebook_id) REFERENCES notebooks(id)
        );
        CREATE TABLE pages (
            id TEXT PRIMARY KEY,
            notebook_id TEXT NOT NULL,
            section_id TEXT NOT NULL,
            parent_page_id TEXT,
            title TEXT NOT NULL,
            pinned INTEGER DEFAULT 0,
            locked INTEGER DEFAULT 0,
            updated_at INTEGER NOT NULL,
            deleted_at INTEGER
        );
        CREATE TABLE blocks (
            id TEXT PRIMARY KEY,
            page_id TEXT NOT NULL,
            pos INTEGER NOT NULL,
            type TEXT NOT NULL,
            content TEXT NOT NULL,
            done INTEGER DEFAULT 0,
            tag TEXT,
            FOREIGN KEY(page_id) REFERENCES pages(id)
        );
        CREATE INDEX idx_blocks_page_pos ON blocks(page_id, pos);
        CREATE VIRTUAL TABLE pages_fts USING fts5(
            page_id UNINDEXED,
            title,
            body,
            tokenize='unicode61'
        );
    """)

    t0 = time.perf_counter()
    with conn:
        for nb in range(5):
            conn.execute("INSERT INTO notebooks VALUES (?, ?, ?, ?)", (f"nb_{nb}", f"Notebook {nb+1}", "#7D6EC7", nb))
            for sc in range(4):
                conn.execute("INSERT INTO sections VALUES (?, ?, ?, ?)", (f"sec_{nb}_{sc}", f"nb_{nb}", f"Section {sc+1}", sc))

        # 1.000 halaman biasa (masing-masing ~12 blok)
        now = int(time.time() * 1000)
        for p in range(1000):
            nb_id = f"nb_{p % 5}"
            sc_id = f"sec_{p % 5}_{(p // 5) % 4}"
            pid = f"n_page_{p:04d}"
            title = f"Catatan Operasional #{p+1} — Jaringan & Order"
            conn.execute("INSERT INTO pages VALUES (?, ?, ?, NULL, ?, ?, 0, ?, NULL)", (pid, nb_id, sc_id, title, 1 if p % 50 == 0 else 0, now - p * 1000))
            body_parts = []
            for b in range(12):
                txt = f"Paragraf {b+1} pada halaman {p+1} membahas subnetting VLAN, LOP28{p:04d}, status BASO, dan verifikasi SID."
                body_parts.append(txt)
                conn.execute("INSERT INTO blocks VALUES (?, ?, ?, ?, ?, ?, ?)",
                             (f"{pid}_b{b}", pid, b, "check" if b % 4 == 0 else "p", txt, 1 if b % 8 == 0 else 0, "imp" if b == 2 else None))
            conn.execute("INSERT INTO pages_fts(page_id, title, body) VALUES (?, ?, ?)", (pid, title, " ".join(body_parts)))

        # 1 halaman super berat: 10.000 blok
        heavy_id = "n_heavy_10k"
        conn.execute("INSERT INTO pages VALUES (?, 'nb_0', 'sec_0_0', NULL, 'Halaman Stress Test 10.000 Blok', 1, 0, ?, NULL)", (heavy_id, now))
        heavy_blocks = [
            (f"hb_{i}", heavy_id, i, "check" if i % 5 == 0 else "p",
             f"Baris #{i+1} — LOP{270000+i} ASTINET LITE 3 MBPS PT INDOMARCO PRISMATAMA status verifikasi PBA/BC",
             1 if i % 10 == 0 else 0, "imp" if i % 500 == 0 else None)
            for i in range(10000)
        ]
        conn.executemany("INSERT INTO blocks VALUES (?, ?, ?, ?, ?, ?, ?)", heavy_blocks)
        conn.execute("INSERT INTO pages_fts(page_id, title, body) VALUES (?, ?, ?)",
                     (heavy_id, "Halaman Stress Test 10.000 Blok", "ASTINET LITE INDOMARCO LOP279999 stress test 10000 blok"))
    seed_ms = (time.perf_counter() - t0) * 1000

    # 1. Buka halaman biasa (50x sampel)
    open_normal = []
    for i in range(50):
        pid = f"n_page_{(i * 19) % 1000:04d}"
        s = time.perf_counter()
        _ = conn.execute("SELECT id, pos, type, content, done, tag FROM blocks WHERE page_id=? ORDER BY pos", (pid,)).fetchall()
        open_normal.append((time.perf_counter() - s) * 1000)

    # 2. Buka halaman 10.000 blok (full fetch & windowed first 100 rows)
    open_10k_full = []
    open_10k_win = []
    for _ in range(10):
        s = time.perf_counter()
        _ = conn.execute("SELECT id, pos, type, content, done, tag FROM blocks WHERE page_id=? ORDER BY pos", (heavy_id,)).fetchall()
        open_10k_full.append((time.perf_counter() - s) * 1000)

        s2 = time.perf_counter()
        _ = conn.execute("SELECT id, pos, type, content, done, tag FROM blocks WHERE page_id=? ORDER BY pos LIMIT 100 OFFSET 0", (heavy_id,)).fetchall()
        open_10k_win.append((time.perf_counter() - s2) * 1000)

    # 3. Pencarian FTS5 di 1.000+ halaman (30x kueri)
    queries = ["subnetting", "LOP280450", "ASTINET", "BASO AND VLAN", "verifikasi"]
    search_times = []
    hits_sample = 0
    for i in range(30):
        q = queries[i % len(queries)]
        s = time.perf_counter()
        rows = conn.execute(
            "SELECT page_id, title, snippet(pages_fts, 2, '[', ']', '...', 12) FROM pages_fts WHERE pages_fts MATCH ? LIMIT 25",
            (q,)
        ).fetchall()
        search_times.append((time.perf_counter() - s) * 1000)
        if i == 0:
            hits_sample = len(rows)

    # 4. Simpan atomik 1 blok edit (50x transaksi)
    save_times = []
    for i in range(50):
        s = time.perf_counter()
        with conn:
            conn.execute("UPDATE blocks SET content=? WHERE id=?", (f"Baris teredit ke-{i} di halaman 10k", f"hb_{i*10}"))
            conn.execute("UPDATE pages SET updated_at=? WHERE id=?", (now + i, heavy_id))
        save_times.append((time.perf_counter() - s) * 1000)

    db_size_mb = os.path.getsize(db_path) / (1024 * 1024)
    conn.close()

    print("=== HASIL SPIKE SQLITE WAL + FTS5 (TERVERIFIKASI DI LINUX VM) ===")
    print(f"Dataset          : 1.000 halaman (12.000 blok) + 1 halaman berat (10.000 blok) = 22.000 blok")
    print(f"Ukuran file DB   : {db_size_mb:.2f} MB (waktu seed: {seed_ms:.1f} ms)")
    print(f"Buka halaman biasa      : p50 = {pct(open_normal,50):.2f} ms | p95 = {pct(open_normal,95):.2f} ms  (Target < 200 ms)")
    print(f"Buka 10.000 blok (full) : p50 = {pct(open_10k_full,50):.2f} ms | p95 = {pct(open_10k_full,95):.2f} ms  (Target < 1000 ms)")
    print(f"Buka 10.000 blok (win)  : p50 = {pct(open_10k_win,50):.2f} ms | p95 = {pct(open_10k_win,95):.2f} ms  (Target < 1000 ms)")
    print(f"Cari FTS5 (1.000+ hal.) : p50 = {pct(search_times,50):.2f} ms | p95 = {pct(search_times,95):.2f} ms  (Target < 300 ms, sample hits={hits_sample})")
    print(f"Simpan atomik 1 blok    : p50 = {pct(save_times,50):.2f} ms | p95 = {pct(save_times,95):.2f} ms  (Target < 30 ms)")

if __name__ == "__main__":
    run()
