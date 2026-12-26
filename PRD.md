# Zeep Print — PRD dan catatan kelanjutan

**Pembaruan 26 Desember 2026. Batch 7 dan 8 selesai di tingkat kode dan simulasi Linux. Berikutnya Batch 9, organisasi dan autentikasi.** Perubahan berada di workspace, belum dirilis. Nomor versi di bawah merupakan target perencanaan.

Tujuan produk adalah pencetakan struk dari aplikasi POS melalui agen lokal dan relay yang bisa dioperasikan sendiri. Kasir perlu mengetahui nasib transaksi sebelum memutuskan mencetak ulang. Teknisi perlu mengelola printer tanpa mengubah kode POS.

## Cara melanjutkan

1. Baca status di sini dan jalankan `git status --short`. Pertahankan perubahan lokal. Commit `da88bb8` merangkum Batch 1–6 tanpa daftar rinci per batch.
2. Gunakan [analisis awal](ANALISIS-PRODUK.md) sebagai catatan kondisi sebelum Batch 7. Nomor baris di sana merujuk ke `3ee0ba7`. Untuk perilaku sekarang gunakan kode dan tes di bawah.
3. Mulai Batch 9 dengan pemisahan data organisasi dan identitas agen dari alias. Jangan mengulang migrasi Batch 7. Setelah setiap batch, perbarui dokumen ini dengan keputusan, tes, batasan, dan titik lanjut.

## Batch 7 — keandalan dan pemulihan

| Lingkup | Implementasi dan kriteria yang dipenuhi |
|---|---|
| Pencegahan duplikasi | Kunci identik dengan permintaan sama mengembalikan ID awal, termasuk setelah restart. Isi berbeda menghasilkan 409. Dashboard menahan klik berulang dan mempertahankan kunci saat respons gagal selama halaman masih terbuka. |
| Batas ACK | Setelah 60 detik, koneksi putus atau relay restart, dispatched menjadi unknown. ACK terlambat dari agen terkait dapat menyelesaikan pekerjaan. |
| Antrean persisten | Simpan queued dan kemudian dispatched sebelum menyerahkan data ke kanal pengiriman. Pekerjaan queued pulih setelah restart. |
| Percobaan ulang | Hanya saat kanal lokal menolak pesan sebelum menerima data. Jeda 1, 2, 4, 8, 16, 32 lalu maksimal 60 detik. Jangan otomatis mengulang unknown atau failed. |
| Pembatalan dan cetak ulang | Dashboard dan API mendukung cancel untuk queued serta reprint dengan kunci baru dan referensi reprint_of. Satu salinan, opsi laci dimatikan. Base64 mentah dikecualikan karena dapat memuat perintah perangkat. |
| Pembersihan antrean | Pemeriksaan tiap detik, termasuk saat agen offline. TTL bawaan 300 detik, nol menonaktifkan batas. Expired keluar dari antrean aktif. Riwayat dan kunci tetap tersimpan. |
| Validasi | Relay memeriksa tipe, bentuk payload, Base64, mode potong, pin laci dan 1–10 salinan. Agen menolak tipe asing tanpa mencetak struk tes. |
| SQLite | Satu relay per basis data. Impor state.json sekali dalam transaksi. Berkas lama tetap ada. JSON rusak menghentikan startup. Lihat [panduan migrasi](selfhost/README.md#batch-7-storage-upgrade). |

### Berkas dan kontrak

- [queue.rs](crates/zeep-relay/src/queue.rs) memuat migrasi, penulisan SQLite, TTL, pengiriman dan batas ACK.
- [main.rs](crates/zeep-relay/src/main.rs) memuat REST, WebSocket, validasi, deduplikasi dan tes. [README](README.md#queue-recovery) menjelaskan pemakaian API.
- [Dashboard](crates/zeep-relay/src/dashboard.html) dan [agen](crates/zeep-agent/src/relay_client.rs) menangani interaksi operator dan eksekusi lokal.
- `POST /v1/print-jobs/:id/cancel` membatalkan antrean. `POST /v1/print-jobs/:id/reprint` menerima `{"idempotency_key":"gerai-1-42-copy-1"}`. Periksa cetakan fisik sebelum mengulang. Status printed hanya mengonfirmasi sukses tulis menurut agen.

### Verifikasi lokal

Dari akar repositori dengan Rust dan Node 22, gunakan perintah berikut. Opsi offline memerlukan dependensi yang sudah tersimpan lokal.

```sh
cargo fmt -p zeep-relay --check
cargo test --workspace --locked --offline
cargo build -p zeep-relay --locked --offline
node crates/zeep-relay/tests/recovery.mjs
```

Hasil Linux mencakup 25 eksekusi tes Rust lulus, 0 gagal. Tes agen dijalankan di target library dan binary. [Simulasi HTTP dan WebSocket](crates/zeep-relay/tests/recovery.mjs) lulus dengan dua penghentian paksa, reconnect, deduplikasi, pembatalan, TTL offline, cetak ulang dan ACK terlambat. Tes memakai direktori sementara. CI Linux dikonfigurasi untuk menjalankan simulasi dengan binary release. CI jarak jauh belum dijalankan di sesi ini.

### Batasan yang perlu dijaga

- Kunci masih opsional dan berlaku global. Gunakan identitas gerai dan pesanan dalam kunci. Identitas agen masih berbasis alias. Sesi kedua dengan ID yang sedang aktif ditolak. Isolasi per organisasi masuk Batch 9.
- Tidak ada jaminan tepat satu cetakan fisik. Periksa printer untuk status unknown. Pengiriman yang sudah diserahkan ke kanal bisa belum mencapai perangkat.
- SQLite menyimpan riwayat penuh. Relay memuat semua pekerjaan ke memori dan memindainya saat memeriksa antrean. Ukur latensi dan kapasitas sebelum memperluas skala. Kebijakan penghapusan historis perlu mempertimbangkan masa deduplikasi.
- Printer fisik, Windows, interaksi dashboard di browser, beban tinggi, dan upgrade data produksi belum diuji. Jangan menjalankan simulasi gangguan pada data produksi.

## Batch 8 — pengelolaan printer

Implementasi tersedia di [desktop](apps/zeep-desktop/src/management.rs), [inventaris bersama](crates/zeep-agent/src/inventory.rs), [transport Linux](crates/zeep-transport/src/linux.rs), [agen](crates/zeep-agent/src/relay_client.rs) dan [relay](crates/zeep-relay/src/queue.rs). Lihat [panduan konfigurasi dan migrasi](README.md#printer-management).

- [x] Pemindaian berkala tanpa restart. Agen mengirim hello sekali dan inventory saat daftar berubah. Relay menandai perangkat yang hilang sebagai offline.
- [x] Registrasi LAN manual berbasis IP dan port, pemeriksaan koneksi, penyimpanan serta penghapusan target.
- [x] ID terpisah dari alias tampilan. Pilihan utama berlaku pada startup desktop dan CLI. POS tetap mengirim printer_id.
- [x] Grup per printer, filter desktop dan informasi grup pada dashboard.
- [x] Status kertas dan penutup atas permintaan untuk TCP yang mendukung DLE EOT. Hasil tidak valid ditampilkan sebagai tidak diketahui.
- [x] Pencocokan kemampuan berdasarkan profil USB, termasuk QR, barcode, potong, resolusi dan status verifikasi profil.
- [x] Panel diagnosis per printer dengan tes TCP, pemeriksaan sensor dan akses cetak tes.
- [x] Impor dan ekspor JSON khusus printer. Skema menolak kolom tambahan seperti token relay.

### Keputusan dan batasan

- Perbarui relay terlebih dahulu. Relay menerima hello versi lama. Agen baru memerlukan device_id sebelum menulis. ID USB lama tidak dialihkan otomatis. Periksa antrean lama dan perbarui pemetaan POS.
- Linux memakai nomor seri jika layak. Printer lokal 0483:070b melaporkan nilai ÿ yang diperlakukan sebagai kosong. Tanpa seri, ID terikat pada pemasangan perangkat. Setelah cabut atau reboot, pilih ulang dan simpan ulang pilihan utama. Duplikat simultan diblokir. Dua unit dengan seri identik yang dipasang bergantian masih sulit dibedakan.
- Identitas LAN mengikuti alamat, Windows mengikuti antrean spooler. Penggantian perangkat di balik alamat atau antrean yang sama tidak bisa dibedakan. Gunakan reservasi IP. Tes TCP mengukur konektivitas saja.
- Interval pemindaian dasar 3 detik ditambah waktu tes LAN hingga 700 ms per alamat secara berurutan. Riwayat perangkat yang tidak hadir tetap disimpan. Status sensor USB, serial dan spooler belum tersedia. Dokumentasi profil belum menjamin kemampuan fisik.

### Verifikasi Batch 8

Jalankan ulang perintah Batch 7 dengan build seluruh workspace, lalu jalankan simulasi tambahan berikut.

```sh
cargo build --workspace --locked --offline
cargo test --workspace --locked --offline
node crates/zeep-relay/tests/recovery.mjs
node crates/zeep-relay/tests/inventory.mjs
```

Hasil lokal Linux pada 26 Desember 2026 mencakup 27 tes Rust lulus tanpa kegagalan. Target binary CLI sekarang memakai library agen sehingga tiga tes lama tidak dijalankan dua kali. Tes unit mencakup pergantian A dan B pada jalur USB yang sama, A kembali melalui jalur baru, ID ganda, konfigurasi dan sensor TCP simulasi. Kedua simulasi integrasi lulus. Tes LAN menjalankan agen dan relay asli dengan server TCP lokal, memeriksa antrean offline, pemulihan, perubahan alias dan restart agen. Tampilan desktop Linux diperiksa dengan konfigurasi sementara. Tidak ada cetakan fisik, pencabutan USB nyata, pengujian Windows atau eksekusi CI jarak jauh.

## Batch 9 — titik mulai

1. Rancang migrasi SQLite untuk organisasi, outlet dan identitas agen persisten. Pertahankan pekerjaan lama dan petakan ke organisasi awal secara eksplisit.
2. Pisahkan kunci idempotensi, daftar agen, printer, pekerjaan dan akses ACK menurut organisasi. Uji dua gerai dengan nama printer dan nomor pesanan sama.
3. Tambahkan pairing per agen, manajemen kunci, peran, pencabutan dan audit. Pastikan impor konfigurasi printer tetap terpisah dari kredensial.
4. Jalankan ulang tes pemulihan dan inventaris sebelum menandai batch selesai.

## Roadmap yang disepakati

| Target | Batch | Ruang lingkup berikutnya |
|---|---|---|
| v0.2 | 7–8 | Keandalan dan pengelolaan printer seperti di atas |
| v0.3 | 9 | Organisasi dan outlet, token per agen, kode atau QR pairing, API key, peran, pencabutan perangkat, audit, isolasi data |
| v0.3 | 10 | Tray, auto-start, layanan latar, minimize ke tray, notifikasi, panduan awal, pembaruan otomatis, diagnosis koneksi |
| v0.4 | 11 | Dashboard real-time, statistik, filter dan paginasi, pemantauan agen, peringatan offline, pengelolaan antrean, CSV, diagnostik jarak jauh |
| v0.4 | 12 | QR raster fallback, logo dan gambar, Unicode raster, lebar khusus, barcode tambahan, font dan skala, kalibrasi, profil terverifikasi |
| v0.5 | 13 | SDK JS/TS, PHP/Laravel dan Python, OpenAPI, webhook HMAC, playground, editor templat, printer virtual |
| v0.5 | 14 | Routing, dapur dan kasir, jadwal, prioritas, failover dengan perlindungan duplikasi, PDF, label, ZPL/TSPL |
| v1.0 | 15 | Installer Windows, paket Linux, penandatanganan, otomasi rilis, backup dan restore, migrasi, uji beban, metrik |
