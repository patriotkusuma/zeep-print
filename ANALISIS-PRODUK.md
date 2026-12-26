# Zeep Print — evaluasi fitur dan kesiapan operasional

Basis audit adalah commit 3ee0ba7. Fokusnya POS dengan satu kasir, restoran dengan beberapa tujuan cetak, dan jaringan gerai. Urutan prioritas didasarkan pada dampak kesalahan transaksi dan kemampuan operator memulihkan layanan. Frekuensi masalah di lapangan belum diukur.

## Keputusan produk

Mulai pilot terbatas dengan satu gerai, printer yang sudah diuji, dan operator yang bisa memeriksa hasil cetak. Tunda perluasan lintas gerai sampai identitas perangkat, isolasi akses, dan pemulihan pekerjaan yang terputus teruji. Untuk restoran, uji tiket dapur secara terpisah karena tiket ganda dapat memicu pembuatan pesanan dua kali.

| Pengguna | Sudah bisa dilakukan | Hambatan utama |
|---|---|---|
| Kasir | Tes lokal, cetak teks dan struk 58/80 mm, potong, buka laci | Sulit memutuskan kapan aman mencetak ulang |
| Teknisi | Deteksi perangkat, tes perintah, ekspor profil TOML, koneksi relay dari desktop | Profil belum terverifikasi dan daftar perangkat jarak jauh bisa usang |
| Pengembang POS | REST, WebSocket agen, empat format konten, deduplikasi, antrean saat agen offline | Hasil ambigu setelah putus koneksi dan validasi terlambat |
| Supervisor | Melihat perangkat dan 50 pekerjaan terbaru di dashboard | Sulit menelusuri pesanan lama, membatalkan antrean, dan memisahkan cabang |

## 24 temuan dan kriteria penerimaan

Rujukan R mengacu ke [relay](crates/zeep-relay/src/main.rs), A ke [agen](crates/zeep-agent/src/relay_client.rs), D ke [dashboard](crates/zeep-relay/src/dashboard.html). Angka menunjukkan baris pada commit audit. Kolom terakhir berisi usulan yang belum diterapkan.

### P0 — sebelum perluasan pilot

| # | Perilaku dan dampak | Hasil yang harus bisa diuji |
|---|---|---|
| 1 | R181, 494, 598. Setelah pengiriman, hanya ACK yang mengakhiri status dispatched. Saat koneksi putus, antrean hanya mengambil queued. Kasir bisa menunggu tanpa batas. | Putuskan koneksi sebelum ACK. Setelah batas waktu, tampilkan “hasil belum diketahui”, terima ACK terlambat dan cegah pengiriman ulang otomatis. |
| 2 | A62, R560–573, 610. Alias membentuk ID agen dan awalan ID printer. Dua kasir bernama sama bisa saling menggantikan. Putusnya sesi lama juga dapat menghapus sesi baru. | Gunakan identitas perangkat persisten dan ID sesi. Sambungkan dua agen beralias sama lalu putuskan sesi lama. Pastikan tujuan tetap benar. |
| 3 | R444–457. Kunci idempotensi berlaku global dan diperiksa sebelum printer. Nomor transaksi sama dari dua gerai bisa mengembalikan pekerjaan gerai lain. | Pisahkan ruang kunci per gerai dan operasi. Permintaan identik mengembalikan ID lama. Perubahan isi dengan kunci yang sama menghasilkan konflik eksplisit. |
| 4 | R250–271, 510. Kegagalan tulis dan rename diabaikan. JSON rusak dibaca sebagai penyimpanan kosong. Antrean serta riwayat deduplikasi berisiko hilang saat restart. | Simulasikan media penuh dan berkas rusak. Pertahankan salinan terakhir, tampilkan kegagalan penyimpanan dan pastikan pekerjaan tersimpan sebelum dikirim. |
| 5 | R232, 312, 342 dan [Compose utama](docker-compose.yml). Kunci kosong mengaktifkan akses terbuka. Satu kunci bersama juga belum membedakan gerai, operator dan agen. | Pisahkan mode demo lokal dan produksi. Uji bahwa operator A hanya melihat gerai A, agen hanya mengonfirmasi tugasnya, dan pencabutan satu kredensial tidak memutus semua gerai. |
| 6 | A263–295. Tipe tidak dikenal masuk ke cetak tes. Teks dengan tipe data keliru menjadi string kosong. Integrasi yang salah bisa menghabiskan kertas dan terlihat sukses. | Tolak tipe dan bentuk payload keliru sebelum antrean dengan pesan per kolom. Pastikan agen tidak menulis byte untuk kasus tersebut. |

### P1 — operasi harian

| # | Perilaku dan dampak | Hasil yang harus bisa diuji |
|---|---|---|
| 7 | A198–222, R598–601. Status printed mengikuti sukses penulisan ke transport. Kertas keluar belum terkonfirmasi. | Bedakan “terkirim ke perangkat” dan “terkonfirmasi” bila printer mendukung umpan balik. Uji saat kertas habis. |
| 8 | R23, 94–95, 192, 584. TTL bawaan 300 detik, nol menonaktifkan batas. Kedaluwarsa diperiksa ketika agen kembali. Dashboard dapat menampilkan antrean basi. | Dengan agen tetap offline, pekerjaan melewati TTL berubah menjadi expired. Uji batas waktu dan TTL nol. |
| 9 | R330–339. Belum ada pembatalan. Pesanan yang dibatalkan saat gerai offline bisa tercetak ketika tersambung kembali. | Batalkan queued secara atomik. Pastikan reconnect melewatinya dan pembatalan setelah dispatch memberi hasil eksplisit. |
| 10 | D232–247. Setiap klik membuat kunci baru. Klik ganda atau pengulangan setelah respons hilang dapat mencetak dua kali. | Pertahankan kunci sampai hasil diketahui, nonaktifkan tombol selama pengiriman dan uji respons hilang. |
| 11 | A190–222. Jumlah salinan dibatasi 1–10 secara diam-diam. Jika salinan kedua gagal, hasil gagal tidak merinci salinan pertama. | Validasi rentang di API. Catat jumlah salinan terkirim dan uji kegagalan kedua dari tiga salinan. |
| 12 | A124–142, R567–584. Daftar dikirim saat hello. Perangkat lama tidak direkonsiliasi penuh ketika daftar berubah. | Cabut dan pasang USB tanpa memulai ulang agen. Perbarui daftar serta tahan pekerjaan untuk perangkat yang hilang. |
| 13 | [Transport](crates/zeep-transport/src/lib.rs#L85) menerima target TCP. A124 hanya mendaftarkan hasil deteksi. Alamat LAN manual belum tersedia melalui konfigurasi relay desktop. | Simpan printer LAN per agen, tes koneksi dan pastikan tetap terdaftar setelah restart. |
| 14 | D116, 192–215. Angka “Printer Online” menghitung semua entri. Pilihan tujuan mencakup printer offline tanpa penanda pada opsi. | Dengan satu online dan dua offline tampilkan 1/3. Jelaskan sebelum kirim bahwa pekerjaan akan masuk antrean. |
| 15 | R408–425, D218. Daftar dibatasi 50 terbaru. Pencarian detail membutuhkan ID. Supervisor sulit melacak transaksi saat jam sibuk. | Temukan transaksi ke-51 lewat filter nomor pesanan, gerai, status dan waktu dengan paginasi. |
| 16 | R163–170, 250–265. Semua pekerjaan dan kunci disimpan dalam satu snapshot yang ditulis ulang. Batas 50 hanya berlaku untuk respons daftar. | Ukur latensi persentil ke-95 dan ukuran disk pada 1.000 serta 100.000 pekerjaan. Terapkan retensi payload terpisah dari masa deduplikasi. |
| 17 | A244–310 dan [Receipt](crates/zeep-escpos/src/receipt.rs#L74). Struk terstruktur membaca beep dan laci dari payload. Teks membaca options. Integrasi bisa kehilangan efek yang diminta. | Tetapkan satu aturan prioritas dan uji empat tipe konten. Cetak ulang struk tidak boleh membuka laci tanpa permintaan eksplisit. |
| 18 | Kelima [profil](profiles/) bertanda verified = false. Dukungan ukuran kertas saja belum membuktikan kecocokan pemotong, QR dan laci. | Catat model, firmware, OS, koneksi, lebar aktual, hasil QR, potong dan laci per perangkat. Tampilkan kemampuan yang sudah diuji. |

### P2 — kemudahan integrasi dan pengembangan produk

| # | Kesenjangan | Hasil yang harus bisa diuji |
|---|---|---|
| 19 | D125–132 hanya menawarkan tiga tipe. Struk JSON yang menjadi contoh utama situs belum dapat dicoba di dashboard. | Sediakan editor struk dengan contoh valid, pratinjau sesuai profil dan pesan validasi sebelum kirim. |
| 20 | [Demo](docs/index.html#L229) menampilkan Es Teh Rp8.000 yang hilang dari contoh API. Harga baris berjumlah Rp42.000 sementara total Rp50.000. | Bangun pratinjau dan JSON dari data yang sama. Bandingkan ketiga baris dan total dengan hasil render Rust. |
| 21 | R330–339, D255. Dashboard mengambil data setiap tiga detik. Belum ada webhook hasil untuk POS. | Kirim peristiwa perubahan status dengan ID unik dan mekanisme pengiriman ulang. Uji penerima offline dan peristiwa duplikat. |
| 22 | R100–110. Permintaan menargetkan satu printer fisik. Restoran harus mengatur pemisahan tiket dapur, bar dan kasir sendiri. | Tambahkan tujuan logis dengan pekerjaan anak per stasiun. Saat bar gagal, ulangi hanya tiket bar. |
| 23 | R330–339, D218–247. Belum ada alur cetak ulang yang mengaitkan pekerjaan baru dengan transaksi asal. | Supervisor bisa melihat alasan, operator, waktu dan ID asal. Salinan diberi tanda CETAK ULANG. |
| 24 | R363–372. Health menampilkan jumlah agen online, printer dan pekerjaan. Antrean tertua serta waktu ACK belum terlihat. | Tampilkan umur antrean aktif, waktu ACK dan kegagalan per gerai. Uji peringatan saat satu gerai berhenti merespons. |

## Urutan pengerjaan yang disarankan

1. **Lindungi transaksi.** Kerjakan 1–6 bersama 10. Gunakan agen simulasi yang mencatat setiap pengiriman. Uji respons hilang sebelum dan sesudah penulisan agar kedua kasus tidak dianggap aman untuk dicoba ulang.
2. **Beri operator kendali.** Kerjakan 7–9, 11–15, 17–18 dan 23. Lakukan satu simulasi jam sibuk dengan dua kasir, printer dicabut, pesanan dibatalkan dan kertas habis. Operator harus bisa menjelaskan nasib setiap transaksi tanpa membaca log Rust.
3. **Ukur sebelum memperluas.** Kerjakan 16 dan 24 sebelum menambah gerai. Pantau duplikasi per 1.000 transaksi, jumlah hasil tak diketahui, usia antrean tertua dan waktu pemulihan. Pisahkan cetak ulang disengaja dari duplikasi.
4. **Permudah adopsi.** Perbaikan 19–20 bisa berjalan mandiri. Dahulukan 21 bila mitra POS perlu sinkronisasi otomatis. Dahulukan 22 bila pilot restoran membuktikan banyak pesanan lintas stasiun.

## Batas bukti

Perintah `cargo test --workspace --locked --offline` lulus dengan 19 tes dan 0 gagal. Temuan berasal dari penelusuran kode dan konfigurasi. Skenario gangguan, uji beban, Windows, printer fisik dan wawancara operator belum dilakukan. Prioritas di atas adalah rekomendasi produk, bukan statistik insiden pelanggan.
