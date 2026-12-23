# FlowCode — Pekerjaan Selesai (`DONE.md`)

Arsip seluruh milestone, checklist `[x]`, dan entri inventaris yang **sudah selesai dan terverifikasi** (dipisahkan dari [ROADMAP.md](./ROADMAP.md) agar fokus kerja tetap ke item yang belum kelar).

> **Catatan verifikasi:** Detail angka tes, SHA-256 fixed-point, dan benchmark ada di [TEST_RESULTS.md](./TEST_RESULTS.md). Matriks kanonis 221 entri ada di [FEATURE_MATRIX.csv](./FEATURE_MATRIX.csv). Arah kerja tersisa & tujuan **keluar dari Rust sepenuhnya** ada di [ROADMAP.md](./ROADMAP.md) dan [SURAT_WASIAT_PENERUS.md](./SURAT_WASIAT_PENERUS.md).

## Ringkasan Status Inventaris (Sinkron 1:1 dengan `FEATURE_MATRIX.csv`)

| Status | Jumlah | File |
|---|---:|---|
| `SUPPORTED` (`[x]`) | **137** | Dokumen ini (termasuk `#007`/`#015` subset bootstrap Fase 3F & `#201` `#[test]`) |
| `IMPL-DETAIL` (`[x]`) | **1** | Dokumen ini (`#161` copy-on-write internal `Arc<BTreeMap>`) |
| `PARTIAL` (`[ ]`) | **5** | [ROADMAP.md](./ROADMAP.md) (`#011`, `#033`, `#151`, `#155`, `#177`) |
| `DEFERRED` (`[ ]`) | **78** | [ROADMAP.md](./ROADMAP.md) |
| **Total** | **221** | **138 selesai · 83 tersisa di `ROADMAP.md`** |

## Milestone Utama yang Sudah Selesai (Snapshot 2026-12-21)

- [x] **Zero-Rust Native Self-Hosting (Phase 1 & Phase 2 — 100%):** `flowc_native_2` + `flow_emit_x64_2` (berjalan di `env -i PATH=/usr/bin:/bin`, tanpa `rustc`/`cargo`/`libc`/`ld`) lulus **`11/11` `examples/phase1/*.flow`** dan **`48/48` `examples/phase2/*.flow` `EXACT_PASS`** (plus `50-module-import-alias/main.flow` di `tests/native_x64.rs`; catatan `examples/phase2/` berisi 49 entri = 48 `.flow` tanpa `20-*.flow` + 1 direktori).
- [x] **Native Fixed-Point Deterministik (`1 == 2 == 3`):** `flowc_1 == flowc_2 == flowc_3` (`1,027,632` B, SHA-256 `27576a6df39c38e14c619980ede1ba6ece1b6d9884d0e7bdf76d10264e5b7189`); split fixed point `main_2/3.flowc` (`407,248` B), `emit_2/3.flowc` (`1,453,694` B), `flowc_native_2/3` (`234,661` B), `flow_emit_x64_2/3` (`822,297` B) identik byte-for-byte (SHA-256 lengkap di [SELF_HOSTING_PLAN.md](./SELF_HOSTING_PLAN.md) & [TEST_RESULTS.md](./TEST_RESULTS.md)).
- [x] **Prefix `file:line:col:` pada `debug.print` (Fase 7B, 2026-12-21):** `compiler_fc/native_x64.flow` kini mem-parse tabel `spans` `.flowc` (dengan padding defensif), menerima `src_label` basename via `compile_flowc_to_elf64_with_source` dari `flowc build --native`, dan menulis `<file|source:id>:<line>:<col>: ` langsung ke `stderr` (`fd=2`). Parity byte-for-byte terverifikasi pada `examples/phase2/48-debug-print.flow` (`48-debug-print.flow:5:5: [1, 2, 3]\n`).
- [x] **Reclaim Buffer Runtime `mmap`/`munmap` & Preservasi Slab `_rt_alloc` (Fase 7A parsial, 2026-12-21):** alokasi `>= 1 MiB` di `_rt_alloc` tidak lagi menimpa slab aktif 1 MiB; buffer tumbuh `fs.read` & `sys.run` langsung mengembalikan buffer lama lewat `sys_munmap` saat menggandakan kapasitas dan memangkas halaman ekor tak terpakai (`_rt_trim_mmap`). Stress test: `read_stress(20x8MB)` `173,252 KB`, `small_stress(2000x2B)` `16,792 KB`, `proc_stress(1x8MB)` `19,520 KB`. *(Reclaiming/RC/GC umum untuk heap nilai user masih terbuka di [ROADMAP.md](./ROADMAP.md).)*
- [x] **Native `flow_fmt` (`compiler_fc/flow_fmt.flow`, Fase 7B, 2026-12-21):** formatter pure-FlowCode (`38,750` B, SHA-256 `51b290386f0eae79f4ae9ef4c407b2055ccc90463b1ac67050f05ba4afaef712`) yang menyamai aturan indentasi kanonis 4-spasi `src/formatter.rs` dengan mode `--check`, `--write`, dan `--stdout`. Terverifikasi byte-for-byte vs `flowcode fmt` (`FMT_EXACT_PARITY_OK`) dan `PHASE1_FMT_CHECK=11/11`.
- [x] **Suite Verifikasi Rust Terakhir:** `cargo +stable fmt --check` PASS, `cargo +stable clippy --all-targets -- -D warnings` PASS (`0` warnings), gabungan tes Rust **`362 passed, 0 failed, 1 ignored`** (`25/25` di `tests/native_x64.rs`).

## Checklist Fase 1–7 yang Sudah Selesai

## Fase 1 — Spesifikasi Produk, Inventaris 221, dan Bahasa Inti

- [x] Tetapkan prioritas produk Flowork OS: aplikasi desktop/GUI, CLI sistem, layanan latar, dan target distribusi pertama.
- [x] Bentuk matriks pelacakan 221 entri dari inventaris lama dan tandai implementasi v1 yang sudah ada dengan bukti file serta tes di `FEATURE_MATRIX.csv`.
- [x] Kelompokkan 221 entri menjadi sintaks/operator, tipe/data, pustaka standar, filesystem/sistem, concurrency/jaringan, FFI/memori, dan atribut/tooling.
- [x] Tentukan ejaan resmi bahasa Inggris untuk MVP; petakan fitur yang didukung ke API kanonis dan catat fitur yang ditunda tanpa API v1.
- [x] Tetapkan keputusan eksplisit untuk fitur berisiko atau platform-spesifik: raw pointer, akses memori, proses, filesystem, thread, socket, environment, dan kompilasi kondisional.
- [x] Lengkapi spesifikasi formal operator dan ekspresi: precedence, associativity, overflow, short-circuit, error, serta kompatibilitas tipe.
- [x] Tetapkan tipe inti MVP yang diterima; catat enum/variant, alias, generics, trait/contract, dan fitur lainnya yang belum punya semantik v1 sebagai pekerjaan fase 2+.
- [x] Lengkapi acceptance tests dan runtime untuk fitur inti MVP, termasuk operator/associativity, field access, scope, errors, serta control flow.
- [x] Buat contoh aplikasi FlowCode end-to-end yang menjalankan fungsi, modul standar, tipe struktur, koleksi, fallback error/absence, branching, dan I/O (`examples/phase1/11-task-summary.flow`).
- [x] Selesaikan fase ini setelah seluruh fitur inti MVP memiliki spesifikasi, bukti implementasi, tes penerimaan, serta keputusan eksplisit untuk fitur yang ditunda.
### Ringkasan Jalur Kerja Fase 2

- [x] Implementasikan dan uji seluruh entri matematika serta angka (`048–062`): overflow checked/saturating/wrapping, pangkat/akar, pembulatan, trigonometri, rentang, NaN, dan klasifikasi/konversi karakter.
- [x] Implementasikan dan uji seluruh operasi teks dan Unicode (`063–077`), termasuk indeks byte/scalar, pencarian, pemotongan, mutasi immutable, dan error batas.
- [x] Implementasikan dan uji seluruh operasi slice/text-join (`204–210`), `Option`/`Result` aman (`119–130`), filesystem project-confined yang aman (`132–138`, `142–143`, `145–147`), serta debug/display/ordering/warning (`031–032`, `036–042`, `044`, `185–190`, `196`, `198`, `200`).
- [x] **Bahasa/operator & alur kontrol tersisa (`001–047`) — keputusan v1 dikunci (2026-12-19)**: `#011` (tetap `stop` tanpa nilai) dan `#033` (tetap `$identifier`) dikunci di batas parsial v1. `#007`/`#015` tetap di luar kontrak v1, tetapi subset tagged-union `enum` + exhaustive `match` untuk bootstrap Fase 3F kini diimplementasikan; sisanya tetap deferred hingga v2+ (lihat [FLOWCODE_V1_SPEC.md](./FLOWCODE_V1_SPEC.md) dan [SELF_HOSTING_PLAN.md](./SELF_HOSTING_PLAN.md)).
- [x] **Konversi, default, ownership & memori (`151`, `155`, `148`, `152–154`, `156–160`) — keputusan v1 dikunci (2026-12-19)**: `#151` dan `#155` dikunci di default primitive `Option`/`Result` pada v1; larangan ekspos layout/heap/raw RC/interior mutability tetap berlaku.
- [x] **Atribut test (`#201`)**: `#[test]` didukung di parser dan `flow test`, dengan validasi atribut tak dikenal/salah posisi dan kompatibilitas `@test_*`; bukti di `tests/track_a_hardening.rs`.
- [x] **Suite kompatibilitas & regresi menyeluruh**: seluruh contoh resmi (`examples/phase1/`, `examples/phase2/`, termasuk `50-module-import-alias/main.flow`) diparse dan di-type-check dalam `tests/examples.rs`, negative tests API deferred ditambahkan, serta matriks `doc/FEATURE_MATRIX.csv` tetap sinkron 1:1 dengan `doc/ROADMAP.md`.
- [x] **Gerbang Keluar (Exit Gate) Fase 2 — Safe Core v1**: syarat (a) keputusan tertulis batas v1 di `FLOWCODE_V1_SPEC.md`, (b) negative tests fitur deferred, (c) formatter, full test suite, dan `cargo clippy --all-targets -- -D warnings` tercatat di [TEST_RESULTS.md](./TEST_RESULTS.md), serta (d) matriks 1–221 bersih tanpa klaim palsu.
### Batch awal Fase 2 — Matematika float/int (inventaris 051–058)

- [x] Verifikasi API `math.abs`, `math.min`, dan `math.max` yang sudah tersedia (051, 056); sinkronkan runtime error `math.abs` dengan deklarasi `OverflowError`.
- [x] Tambahkan `math.pow` untuk int/float dengan tipe campuran ditolak, overflow pangkat integer terlapor, dan pangkat float mengikuti IEEE-754 (052).
- [x] Tambahkan akar kuadrat/kubik dan trigonometrik radian (053, 055).
- [x] Lengkapi pembulatan floor/ceil/nearest/trunc dan error rentang konversi integer (054).
- [x] Tambahkan clamp bertipe dengan validasi batas dan pemeriksaan NaN/infinity/finite (057–058).
- [x] Tambahkan tes runtime/type checker positif dan negatif serta benchmark Rust setara; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
- [x] Perbaiki parsing argumen fungsi berurutan yang berupa nama variabel agar tidak tergabung sebagai pemanggilan fungsi bersarang.
- [x] Tambahkan `math.checked_add/sub/mul/div/rem/neg -> Option<int>` dengan `None` untuk overflow atau pembagian nol (048).
- [x] Tambahkan `math.saturating_*`; overflow berhenti pada batas signed 64-bit, sementara div/rem melaporkan pembagian nol sebagai `MathError` (049).
- [x] Tambahkan `math.wrapping_*`; overflow membungkus signed 64-bit, sementara div/rem melaporkan pembagian nol sebagai `MathError` (050).
- [x] Uji type checker, overflow batas, operasi MIN/-1, nol, fallback/error, contoh resmi, serta benchmark Rust setara; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
- [x] Selesaikan batch angka/karakter 048–062; pekerjaan teks berlanjut di inventaris 063–077.
### Batch Fase 2 — Klasifikasi karakter (inventaris 059–062)

- [x] Tambahkan API `char` berbasis satu Unicode scalar untuk klasifikasi alfabetik, numerik, alfanumerik, whitespace, uppercase, dan lowercase.
- [x] Tambahkan `char.digit_value -> Option<int>` untuk digit ASCII; nilai kosong, multi-scalar, dan non-ASCII menghasilkan `None`.
- [x] Dokumentasikan perilaku Unicode dan batasan string karakter tunggal; tambahkan contoh Fase 2 dan tes positif/negatif.
- [x] Bandingkan benchmark 640 operasi dengan Rust yang setara; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
- [x] Validasi seluruh batch dengan format, suite tes, dan Clippy strict.
- [x] Selesaikan entri numerik overflow checked/saturating/wrapping (048–050); lanjutkan ke batch numerik/karakter berikutnya yang belum selesai.
### Batch Fase 2 — Manipulasi dan pencarian teks (inventaris 063–077)

- [x] Dokumentasikan kontrak teks immutable, UTF-8 byte length/search indices, Unicode scalar indices, batas insert/remove, dan perilaku empty input.
- [x] Tambahkan `text.append`, `last`, `remove_last`, `insert`, `remove`, dan `clear`; edit indeks scalar invalid mengembalikan `BoundsError`.
- [x] Tambahkan `text.byte_length`, `is_empty`, `contains`, `starts_with`, `ends_with`, dan `find -> Option<int>` dengan byte offset UTF-8.
- [x] Tambahkan `text.bytes -> list<int>` untuk iterasi byte UTF-8 sebagai nilai 0–255; bukan raw pointer atau akses memori tak aman.
- [x] Lengkapi contoh teks yang mencakup string literal, replace, trim, split/join, casing, dan konversi yang sudah tersedia.
- [x] Uji type checker, fallback/error, empty string, batas indeks, beberapa byte per scalar, byte offset pencarian, serta contoh resmi.
- [x] Bandingkan benchmark operasi teks dengan Rust yang setara; verifikasi keluaran identik sebelum timing, termasuk scalar dan byte extraction.
- [x] Validasi seluruh batch dengan format, suite tes, dan Clippy strict.
- [x] Selesaikan inventaris teks 063–077 dengan API immutable; hasil benchmark dan iterasi optimasi dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Operasi list (inventaris 078–088, 102–105)

- [x] Tambahkan list kosong/capacity reservation dengan `CapacityError` eksplisit untuk kapasitas negatif, tidak terwakili, atau gagal alokasi.
- [x] Tambahkan last/remove-last, insert dengan pergeseran, dan swap-remove dengan batas teruji serta daftar sumber tetap immutable.
- [x] Tambahkan clear/extend, structural contains, reverse/sort, dan dedup bersebelahan.
- [x] Dokumentasikan sambungan dua list melalui API immutable `collections.extend` beserta urutan, tipe, kasus kosong, dan benchmark Rust.
- [x] Dukung transformasi list dengan named function callback melalui `| map call function args...`; callback ditipekan dan output menjadi list bertipe baru.
- [x] Dukung filter-map melalui named callback bertipe `Option<T>`; hanya `Some` menjadi output.
- [x] Pertahankan `collections.at`/`count`; uji Option untuk akses aman dan tipe yang tetap terinferensi setelah operasi list.
- [x] Tambahkan contoh CLI, checker/runtime edge tests, spesifikasi kompleksitas/urutan, dan benchmark setara Rust yang memeriksa output sama.
- [x] Catat perbandingan 1,664 operasi list dan selisih interpreter/native di [TEST_RESULTS.md](./TEST_RESULTS.md).
- [x] Dukung filter list memakai named predicate callback (`| filter call predicate args...`); tipe predicate wajib bool dan elemen/urutan sumber tetap aman.
- [x] Uji predicate valid/tidak valid, parameter tambahan, list kosong, callback dari modul lokal, dan contoh runnable.
- [x] Bandingkan filter 128 integer dengan `Vec::into_iter().filter` Rust; hasil identik, selisih interpreter/native dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
- [x] Uji transformasi list, inferensi tipe hasil, list kosong, callback modul, dan bandingkan workload setara dengan iterator `map` Rust.
- [x] Tambahkan `collections.flatten(list<list<T>>)`, jaga urutan nested iteration, dan uji outer/inner empty, checker, contoh, serta benchmark `Vec::into_iter().flatten` Rust.
### Batch Fase 2 — Konstruktor dan lookup map (inventaris 089–090, 092–094)

- [x] Pertahankan map terurut dan immutable; tambahkan `contains_key` serta `get_or` bertipe dengan checker dan tes mismatch.
- [x] Dokumentasikan urutan key lexicographic dan semantik default yang tidak mengubah map.
- [x] Tambahkan contoh map dan tes CLI/runtime untuk key tersedia/hilang, default, dan map unchanged.
- [x] Jalankan benchmark map lookup/default/update setara Rust; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Iterasi map (inventaris 095)

- [x] Tambahkan `collections.keys` dan `collections.values`; keduanya mengikuti urutan key lexicographic yang sama dan dapat ditelusuri bersamaan berdasarkan indeks.
- [x] Uji signatures, tipe tak sesuai, map kosong, urutan key/value, contoh resmi, dan pemakaian loop.
- [x] Jalankan benchmark setara Rust untuk lookup, update, dan iterasi key/value; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Set terurut (inventaris 096–097)

- [x] Tambahkan `Set<int>` dan `Set<string>` immutable dengan urutan deterministik; duplikat diabaikan dan tipe lain ditolak.
- [x] Tambahkan tambah/hapus/cek keanggotaan, union/intersection/difference, konversi terurut ke list, count/clear, dan loop langsung.
- [x] Uji type annotation, inference set kosong, mixed/unsupported type, duplicate, missing removal, operasi aljabar, urutan, immutability, contoh CLI, dan output benchmark.
- [x] Benchmark set ukuran 16 melawan Rust `BTreeSet`, validasi keluaran identik, serta catat optimasi clone; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
- [x] Implementasikan operasi antrean immutable pada `list<T>`: `prepend`/`add` untuk kedua ujung dan `remove_first`/`remove_last` untuk mengambil ujung; operasi pada list kosong tidak mengubah hasil.
- [x] Tambahkan checker/runtime tests, contoh, dokumentasi kompleksitas, serta entri matriks untuk inventaris 098–099.
- [x] Jalankan benchmark setara Rust `VecDeque` dengan warmup dan 7 sampel x 1,000 iterasi; hasil dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md); priority queue tetap batch tersendiri (100).
### Batch Fase 2 — Prefix dan suffix list (inventaris 109)

- [x] Tambahkan `collections.take` dan `collections.skip` pada list immutable; jumlah negatif menghasilkan `BoundsError`, jumlah yang melewati panjang list dipotong aman ke batas.
- [x] Uji signatures, tipe parameter, list kosong, nol, batas lebih panjang dari list, input negatif, immutability, dan contoh.
- [x] Bandingkan dengan Rust `Vec` iterator yang mengambil/melewati prefix setara; validasi output sebelum timing dan simpan hasil di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Reduksi integer list (inventaris 115)

- [x] Tambahkan `collections.sum` dan `collections.product` untuk `list<int>` dengan hasil `Result<int, OverflowError>`; identitas list kosong adalah 0 dan 1. `collections.count` yang sudah ada memenuhi bagian jumlah item.
- [x] Uji signatures, tipe tak sesuai, list kosong, hasil normal, serta overflow penjumlahan dan perkalian.
- [x] Benchmark checked reductions terhadap Rust `Vec` dengan output tervalidasi sebelum timing; hasil disimpan di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Nilai minimum dan maksimum (inventaris 116)

- [x] Tambahkan `collections.min` dan `collections.max` untuk list integer/string, dengan hasil `Option<T>` agar list kosong ditangani eksplisit.
- [x] Tolak tipe yang tidak memiliki urutan total pada kontrak API ini; uji anotasi, urutan numeric/lexicographic, list kosong, dan tipe tidak didukung.
- [x] Bandingkan pemindaian min/max setara Rust dan catat validasi output serta benchmark di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Pencarian nilai dan indeks (inventaris 117)

- [x] Tambahkan `collections.find` dan `collections.index_of` untuk mengambil kecocokan nilai pertama atau indeks nol-based sebagai `Option`; pencarian memakai structural equality.
- [x] Uji type-check, ketidakcocokan tipe, duplikat, nilai hilang, list immutable, dan contoh.
- [x] Bandingkan pencarian FlowCode dengan Rust `Vec::find`/`position` dan catat hasil terverifikasi di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Agregasi any/all boolean (inventaris 118)

- [x] Tambahkan `collections.any` dan `collections.all` untuk `list<bool>`, dengan identitas list kosong false/true.
- [x] Uji list kosong dan tak kosong, nilai true/false, type-check positif/negatif, serta contoh.
- [x] Benchmark setara Rust `any`/`all` atas slice bool dan catat output serta pengukuran di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Iterasi dalam urutan terbalik (inventaris 110)

- [x] Gunakan `collections.reverse(list<T>)` yang sudah tersedia, lalu loop pada list hasil untuk traversal terbalik tanpa mengubah sumber.
- [x] Tambahkan acceptance test dan contoh yang memverifikasi urutan traversal serta immutability.
- [x] Gunakan hasil benchmark list yang sudah mencakup operasi reverse; output Rust/FlowCode divalidasi di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Ekstraksi langsung Option/Result (inventaris 119)

- [x] Tambahkan `option.unwrap(Option<T>) -> T` dan `result.unwrap(Result<T, E>) -> T`; `None`/`Err` menghentikan run dengan runtime error berposisi, bukan panic host.
- [x] Uji type-check positif/negatif, nilai sukses, kegagalan `None`/`Err`, posisi error, dan contoh runnable.
- [x] Pesan gagal kustom ditangani terpisah pada inventaris 120.
### Batch Fase 2 — Pesan error kustom untuk Option/Result (inventaris 120)

- [x] Tambahkan `option.expect(Option<T>, string)` dan `result.expect(Result<T, E>, string)` dengan pesan yang disertakan pada runtime error berposisi saat gagal.
- [x] Uji type-check, nilai sukses, pesan custom pada `None`/`Err`, detail error Result, dan posisi kegagalan; sertakan contoh runnable.
- [x] Catat kontrak API dan hasil validasi pada spesifikasi, matriks fitur, dan [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Fallback nilai Option/Result (inventaris 121)

- [x] Verifikasi `value | fallback` mengambil nilai pada `Some`/`Ok` dan default pada `None`/`Err`, dengan tipe fallback yang sama seperti nilai sukses.
- [x] Tambahkan tes checker positif/negatif dan runtime untuk keempat cabang serta contoh runnable; fallback hanya dievaluasi ketika nilai tidak tersedia/gagal.
- [x] Dokumentasikan perilaku dan perbedaan dari `| fail name`; catat validasi pada [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Fallback fungsi Option/Result (inventaris 122)

- [x] Tambahkan `value | call function_name args...` untuk memanggil fungsi bernama secara lazy pada `None`/`Err`; fungsi hanya menerima argumen eksplisit dan harus mengembalikan tipe sukses yang sama.
- [x] Uji type-check argumen/hasil, cabang sukses yang tidak menjalankan fungsi alternatif, serta pemanggilan alternatif pada kegagalan Option dan Result.
- [x] Dokumentasikan batasan tanpa closure/function values dan bedanya dengan `| fail name`; catat validasi pada [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Default, propagasi, dan combinator Option/Result (inventaris 123–130)

- [x] Tambahkan default scalar bertipe untuk Option/Result (`int`, `float`, `bool`, `string`), status boolean, dan propagasi `| propagate` keluar dari fungsi non-main.
- [x] Tambahkan transformasi lazy dengan fungsi bernama: `| map call`, `| map_err call`, serta `| and_then call`, termasuk checker untuk tipe payload, error, dan hasil callback.
- [x] Tambahkan konversi `result.to_option` dan `option.ok_or`; uji sukses, gagal, callback types, dan early return.
- [x] Tambahkan acceptance example dan sinkronkan kontrak spesifikasi/matriks serta hasil di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Keputusan aman — Borrowed Option/Result (inventaris 131)

- [x] Tunda API peminjaman isi: bahasa v1 belum memiliki reference type atau borrow/lifetime checker, sehingga klaim peminjaman aman tidak dapat dijamin oleh runtime yang menyimpan nilai owned. Matriks mencatat prasyarat sebelum implementasi.
### Batch Fase 2 — Baca teks dan bytes file (inventaris 132)

- [x] Pertahankan `fs.read` untuk teks UTF-8 dan tambahkan `fs.read_bytes` yang mengembalikan `Result<list<int>, IoError>` dengan byte unsigned, memakai path confinement yang sama.
- [x] Uji byte non-UTF-8 dan batas 0/255, tipe hasil, contoh runnable, serta output untuk file yang ada; sinkronkan matriks dan spesifikasi.
### Batch Fase 2 — Filesystem dan terminal (inventaris 133–142)

- [x] Verifikasi `fs.write`, `fs.remove`, dan `io.ask`; tambahkan `fs.copy`, `fs.rename`, `fs.remove_dir_all`, `fs.create_dir_all`, `fs.read_dir`, dan `fs.metadata`.
- [x] Jaga seluruh operasi dalam project root, cegah penghapusan root/symlink rekursif, urutkan nama direktori, dan tolak nama entri yang bukan UTF-8 alih-alih mengubahnya secara lossy.
- [x] Uji API positif/negatif, metadata, hasil file system, batas path/symlink, dan terminal EOF/UTF-8; perbarui contoh serta catatan validasi.
- [x] Tunda file handles, mode append berbasis handle, dan streaming buffer (#139–141) sampai semantik ownership, penutupan/resource lifetime, dan antarmuka streaming didefinisikan.
### Batch Fase 2 — Path utilities, conversions, dan memory boundaries (inventaris 143–152)

- [x] Tambahkan `io.flush`; path-kind checks `fs.is_file`/`fs.is_dir`; pure path helpers `fs.join`, `fs.parent`, `fs.file_name`, dan `fs.extension`.
- [x] Verifikasi kontrak konversi yang sudah ada: `convert.to_str` untuk primitive display dan `convert.to_int`/`to_float` sebagai `Result` untuk parsing string.
- [x] Tambahkan tes checker/runtime, pemeriksaan flushing host writer, dan contoh runnable untuk path helpers.
- [x] Tunda nominal Path, deep clone yang teramati, default generic/collection, dan pelepasan memori eksplisit karena kontrak tipe, ownership, dan lifetime belum tersedia; tandai dukungan konversi/default sebagai parsial.
### Keputusan aman — Mutable memory dan concurrency (inventaris 153–162)

- [x] Catat swap/replace/take-reset binding sebagai deferred: v1 belum menentukan API mutasi binding berbasis reference atau aturan pengembalian nilai lama/default.
- [x] Jangan memublikasikan ukuran layout/alokasi/free/RC/interior-mutability sebagai bahasa API; runtime mengelola owned values dan kapasitas sendiri.
- [x] Verifikasi copy-on-write map: edit menghasilkan versi baru dan mempertahankan map versi lama; implementation detail memakai `Arc::make_mut`, bukan jaminan memori lintas platform.
- [x] Tunda thread API, atomics yang dapat diakses bahasa, dan shared mutable state sampai kontrak ownership, hasil, cancellation, dan shutdown siap.
### Keputusan aman — Sinkronisasi antar-thread (inventaris 163–173)

- [x] Tunda join/result, yield, park/unpark, dan jumlah core CPU: belum ada model thread/scheduler atau kontrak hasil, error, cancellation, dan shutdown.
- [x] Tunda mutex dan read-write lock: belum ada aturan ownership lintas-thread, deadlock/re-entrancy, maupun semantik lock poisoning.
- [x] Tunda channel dan atomics: belum ada batas tipe yang aman dikirim antar-thread, backpressure, penutupan/cancellation, atau kontrak memory ordering.
- [x] Tunda once/lazy global dan barrier: belum ada aturan inisialisasi bersamaan, siklus/failure initializer, participant count, atau pembatalan barrier.
- [x] Pertahankan semua entri 163–173 sebagai deferred di matriks; buka kembali hanya bersama desain scheduler dan tes lifecycle, shutdown, error, deadlock, serta batas resource.
### Batch Fase 2 — Argumen CLI dan batas kapabilitas sistem (inventaris 174–184)

- [x] Tambahkan `sys.args -> list<string>` dari argumen UTF-8 eksplisit setelah `--` pada `flow run file.flow`; flag CLI sebelum pemisah tetap milik CLI, argumen setelahnya diteruskan apa adanya, dan argumen non-UTF-8 ditolak eksplisit.
- [x] Tunda baca/ubah environment (#175) sampai tersedia opt-in/allowlist host, kebijakan snapshot, dan kontrak nama/value non-Unicode.
- [x] Tunda pembacaan working directory (#176): runtime memakai project root untuk filesystem dan `sys.run`, tetapi tidak mengekspos path host/proses sebagai cwd aplikasi.
- [x] Pertahankan `sys.run` sebagai partial (#177): opt-in CLI dan argv tanpa shell tetap dipertahankan; timeout, batas output, dan environment child yang dibersihkan dengan allowlist sudah diuji, sedangkan cancellation caller belum didukung.
- [x] Tunda penghentian proses dengan kode (#178) sampai exit semantics tidak melewati flush/cleanup/test-runner dan dapat diuji pada host embedding.
- [x] Pertahankan `sys.now` (#180) sebagai timestamp Unix epoch milidetik; ini wall clock, bukan sumber elapsed-time yang monotonik.
- [x] Tunda elapsed timer (#179) dan tipe Duration (#181) sampai unit, overflow, monotonic clock, dan interaksi teruji dengan wait/cancellation ditetapkan.
- [x] Tunda TCP server/client dan UDP (#182–184) sampai izin jaringan, resolusi alamat, timeout, buffer, resource limit, dan socket ownership/close semantics dirancang.
### Batch Fase 2 — Priority queue, iterasi callback, dan algoritma slice (inventaris 100, 113–114, 204–210)

- [x] Tambahkan `PriorityQueue<int>` dan `PriorityQueue<string>` immutable (`collections.priority_queue_new/push/peek/remove_max/values`) dengan urutan descending saat iterasi (`examples/phase2/09-priority-queue.flow`).
- [x] Tambahkan `| for_each call action extra_args...` (`#113`, `examples/phase2/46-list-for-each.flow`) dan `| fold call reducer initial extra_args...` (`#114`, `examples/phase2/47-list-fold.flow`) memakai named functions tanpa closure.
- [x] Tambahkan algoritma slice owned `collections.chunks`, `windows`, `split_at`, `binary_search`, `copy`, dan `fill` (`#204–209`, `examples/phase2/27-list-algorithms.flow`) serta `text.join` (`#210`).
- [x] Verifikasi benchmark setara Rust untuk masing-masing batch dan catat hasilnya di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — I/O, debug tools, display, ordering, alias, dan warning (inventaris 024, 031–032, 036–042, 044, 149–150, 185–190, 196, 198, 200)

- [x] Verifikasi `io.write` (`#031`, `examples/phase2/38-io-write.flow`), `io.show_error` ke stderr terpisah (`#032`, `examples/phase2/39-io-stderr.flow`), dan `sys.target_os` (`#044`, `examples/phase2/45-sys-target-os.flow`).
- [x] Tambahkan `debug.format` (`#185`, `examples/phase2/26-debug-format.flow`), `debug.print` (`#036`, `examples/phase2/48-debug-print.flow`), `debug.assert` (`#041`, `examples/phase2/40-debug-assert.flow`), `debug.fail` (`#037`, `examples/phase2/41-debug-fail.flow`), serta marker fatal `debug.todo`, `debug.unimplemented`, dan `debug.unreachable` (`#038–040`, `examples/phase2/42–44`).
- [x] Tambahkan human-readable struct Display (`#186`, `examples/phase2/29-human-display.flow`), generated structural ordering (`#188`, `examples/phase2/31-struct-ordering.flow`), `Set<#Struct>` (`#189`, `examples/phase2/32-struct-sets.flow`), dokumentasi value-copy (`#190`, `examples/phase2/28-value-copy.flow`), dan behavior bawaan struct (`#196`).
- [x] Tambahkan alias impor modul `use name as alias` (`#024`, `examples/phase2/50-module-import-alias/`), konversi numerik eksplisit `convert.int_to_float`/`float_to_int` (`#149–150`, `examples/phase2/49-numeric-conversions.flow`), warning ignored-return (`#200`, `examples/phase2/30-ignored-return-warning.flow`), dan flag `--no-warnings` (`#198`).
- [x] Pastikan setiap batch di atas memiliki benchmark perbandingan Rust atau alasan N/A yang dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
### Batch Fase 2 — Penutupan Celah Parsial & Prasyarat Ekspansi v2+ (inventaris 011, 033, 151, 155, 177, 219–221)

- [x] Putuskan nasib `#011` (`stop <value>`): **dikunci (2026-12-19)** — tetap `stop` tanpa nilai di v1; loop-result expression ditunda ke v2+ (lihat [FLOWCODE_V1_SPEC.md](./FLOWCODE_V1_SPEC.md)).
- [x] Putuskan nasib `#033` (string formatting): **dikunci (2026-12-19)** — cukup interpolasi `$identifier` di v1; format specifier/buffer output (`#034`) ditunda ke v2+.
- [x] Putuskan nasib `#151` dan `#155`: **dikunci (2026-12-19)** — tetap hanya primitive `Option`/`Result` defaults di v1; default generik dan binding take-reset ditunda ke v2+.
- [x] Rancang penguatan kapabilitas `sys.run` (`#177`): tetap partial capability-gated di v1; timeout wall-clock, batas capture stdout/stderr, dan allowlist environment child process sudah diuji; cancellation caller dan perlindungan OS-level tetap terbuka sebelum distribusi kode tak tepercaya (Fase 5C).
- [x] Tambahkan negative acceptance tests eksplisit yang memverifikasi fitur `DEFERRED` (sintaks di `tests/parser.rs`/`tests/checker.rs` serta API stdlib seperti `enumerate`, `zip`, `fs.open`, `sys.env`, `net.tcp_listen`, `thread.spawn` di `tests/examples.rs`) ditolak dengan diagnostic bersih.
- [x] Tetapkan dukungan minimum Test Runner/Debugger: `#201` tersedia sebagai `#[test]`; `#221` tersedia sebagai backtrace tooling. `#219–220` fatal hook/catch tetap deferred karena runner menyediakan expected runtime error tanpa mekanisme fatal global.
## Fase 3 — Typed IR, Compiler Mandiri, Test Runner, Debugger, dan Self-Hosting

- [x] Selesaikan audit seluruh 221 entri inventaris Fase 2 dan catat disposisi jujur di `FEATURE_MATRIX.csv` (137 didukung, 1 detail runtime internal, 5 parsial, 78 ditunda).
- [x] Tetapkan kontrak pipeline compiler di [FLOWCODE_V1_SPEC.md](./FLOWCODE_V1_SPEC.md): input/project, diagnostics, module resolution, persyaratan typed IR, batas optimasi, target artifact, capability/runtime ABI, reproducibility, dan compatibility/versioning.
- [x] Pisahkan frontend project-check ke API library `compiler::check_project` (`src/compiler.rs`); CLI `check`/`run` memakai loader, checker, warning, dan source metadata yang sama (`CheckedProject`).
- [x] Jadikan `ExperimentalBytecode` backend eksplisit di `compiler::Backend`, hanya menerima `CheckedProject`, memvalidasi ulang tipe di batas compile publik, dan melaporkan syntax yang tidak didukung dengan source position.
### 3A — Typed IR & Validasi Invariant

- [x] Definisikan modul Typed IR (`src/ir.rs`) sebagai satu-satunya input wajib bagi backend produksi (`Backend::BytecodeV1`).
- [x] Pastikan setiap expression, binding, parameter, struct field, call target, return value, dan statement pada IR menyimpan **tipe konkret** (tanpa tipe unresolved/unknown; `IrType::Uninhabited` hanya diizinkan bersarang di dalam container/wrapper kosong dan ditolak pada posisi top-level).
- [x] Gunakan **symbol ID ter-resolve** untuk variabel, parameter, fungsi, struct, field, dan modul—tidak bergantung pada pencarian ulang nama string saat lowering/eksekusi.
- [x] Pertahankan `source_id` dan `span` (baris/kolom awal–akhir) di setiap node IR agar diagnostic compile-time, runtime error, dan debug info tetap akurat setelah lowering.
- [x] Nyatakan alur kontrol secara eksplisit: struktur kontrol tervalidasi untuk branch (`yes`/`no`), loop (`loop n`, `loop bool`, `collection -> loop`), `stop`, `next`, `back`, `| propagate`, dan error paths (`| fail`).
- [x] Jaga satu sumber kebenaran antara `src/checker.rs` dan konstruksi Typed IR (`checker::resolve_module_types` dan `Checker::check_expression`/`standard_call` digunakan ulang langsung).
- [x] Bangun **IR verifier** (`ir::verify`) yang memvalidasi invariant tipe, symbol scope, `loop_depth` untuk `stop`/`next`, mutabilitas `Assign`, kelengkapan/tipe `back` (termasuk konteks `fail`), dan ID target sebelum backend menerima IR.
- [x] Pastikan IR tidak menyelundupkan semantik di luar kontrak v1 (borrow, closure capture, raw pointer, native layout, concurrency tersembunyi).
- [x] Tambahkan unit/integration tests lowering + verifier (`tests/ir.rs`: kasus sukses, determinisme, top-level `Uninhabited`, korupsi invariant IR, dan cakupan modul multi-file + pipeline callback bernama di `tests/vm_differential.rs`).
### 3B — Keputusan Target, Format Artefak, & Runtime ABI

- [x] Tetapkan target triple/arsitektur awal produk (Linux `x86_64-unknown-linux-gnu` Tier 1, bytecode `.flowc` portabel Tier 2, `native_x64` eksperimental, `wasm32-*` Fase 6) dan dokumentasikan matriks platform didukung di [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md).
- [x] Putuskan arsitektur backend produksi pertama (**dikunci 2026-12-19**, lihat [FLOWCODE_V1_SPEC.md](./FLOWCODE_V1_SPEC.md)): **bytecode ter-serialisasi berversi + VM FlowCode mandiri** terlebih dahulu (portabel ke desktop & WebAssembly, deterministik, source map mudah untuk `flow debug`, tanpa `rustc`). Spike native x86-64 yang terbatas tetap eksperimental dan bukan pengganti backend produksi atau gerbang conformance.
- [x] Rancang & implementasikan format artefak `.flowc` yang berversi (`src/artifact.rs`): magic header `FLWC`, `FORMAT_VERSION = 1`, `ABI_VERSION = 1`, tabel konstanta/string/struct/fungsi, opcode, bitflag kapabilitas, source map span, decoding count secara incremental, validasi referensi/index/jump/local sebelum VM, serta checksum FNV-1a 64-bit (deteksi korupsi tak sengaja, bukan autentikasi).
- [x] Definisikan runtime ABI & kontrak kapabilitas eksplisit sebagai spesifikasi eksternal stabil di [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md): pemetaan `sys.args`, `sys.target_os`, project root, `stdin`/`stdout`/`stderr`, `io.flush`, `fs.*`, `sys.run` (opt-in), error format, dan exit status.
- [x] Tetapkan & terapkan aturan **build deterministik & reproducible**: urutan modul/simbol kanonis, tanpa timestamp, tanpa absolute build path, tanpa environment host tersembunyi, dan checksum artefak yang stabil untuk input identik (teruji di `tests/ir.rs` & `tests/vm_differential.rs`).
- [x] Rancang batas toolchain: bedakan dengan tegas dependensi developer bootstrap (Rust/Cargo) dari kebutuhan pengguna akhir (tidak memerlukan `rustc` untuk compile/run/test/debug) di [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md).
### 3C — Backend Compiler Produksi, Conformance, & Optimasi

- [x] Implementasikan backend produksi (`Backend::BytecodeV1` di `src/compiler.rs`) yang hanya mengonsumsi Typed IR tervalidasi dan menghasilkan artefak mandiri (CLI `flow build <entry.flow> -o <out.flowc>`).
- [x] Pertahankan `ExperimentalBytecode` terisolasi sebagai referensi eksperimen sambil `BytecodeV1` melengkapi conformance penuh.
- [x] Implementasikan loader/executor artefak (`flow exec <program.flowc>`, `artifact::decode`, `vm::run`) yang memvalidasi magic header, versi format/ABI, checksum FNV-1a payload, tabel referensi, local slot, jump bounds, source-map lengths, dan batas eksekusi (`MAX_CALL_DEPTH = 256`, `MAX_EXECUTION_STEPS = 1_000_000`) sebelum/saat eksekusi. FNV mendeteksi kerusakan tak sengaja, bukan autentikasi.
- [x] Bangun **differential test suite** (`tests/vm_differential.rs`) yang menjalankan program identik di interpreter (`src/runtime.rs`) dan `BytecodeV1` VM (59/59 contoh Phase 1/2 tanpa skip, termasuk fixture `07-read-fallback.flow` & `22-read-bytes.flow`, 7 kasus inline, dan CLI multi-module), membandingkan stdout, stderr, error message, dan source position.
- [x] Bangun **conformance suite** penuh untuk seluruh 59 contoh resmi `examples/phase1/` dan `examples/phase2/` tanpa skip pada `BytecodeV1` VM vs interpreter.
- [x] Tambahkan negative tests eksplisit (`backend_rejects_deferred_and_unverified_inputs`) untuk memastikan fitur `DEFERRED` dan IR tak terverifikasi tetap ditolak sebelum bytecode generation.
- [x] Pass optimasi **semantics-preserving** awal (`ir::optimize`: overflow-safe constant folding, safe identity simplification, constant-branch pruning, empty-loop & unreachable-statement elimination) diaktifkan pada `Backend::BytecodeV1` dengan pre/post `ir::verify` serta lulus suite `tests/ir.rs` (termasuk uji overflow/div0 tidak ter-fold) dan `vm_differential`.
- [x] Ukur performa `BytecodeV1` VM vs AST interpreter vs Rust native pada workload, algoritma, input, dan output yang sepadan (`benches/vm_vs_interp.rs`); hasil terpisah compile/decode/steady-state dicatat di [TEST_RESULTS.md](./TEST_RESULTS.md).
### 3D — FlowCode Test Runner Mandiri (`flow test`)

- [x] Rancang & implementasikan kontrak `flow test` (`src/test_runner.rs`): discovery deterministik file `test_*.flow`/`*_test.flow`, fungsi nol-argumen `#[test]` dan `@test_*`, flag `--filter`, `--backend vm|interp`, `--json`, dan `--allow-process` (default deny).
- [x] Sinkronkan keputusan dengan inventaris `#201` (atribut/penanda fungsi test pada bahasa FlowCode): sintaks resmi `#[test]` kini didukung di `parser.rs` (`FunctionDecl::is_test`) dan `test_runner.rs` (backward-compatible dengan konvensi `@test_*`; atribut tak dikenal/`#[test]` tanpa `@function` ditolak eksplisit).
- [x] Implementasikan isolasi per test: state runtime/VM bersih, direktori sementara terisolasi per test (`TempSandbox`) untuk `fs.*`, kapabilitas `sys.run` default deny, serta batas langkah/kedalaman panggilan standar.
- [x] Dukung assertion standar (`debug.assert`), serta API runner untuk **expected compile error** dan **expected runtime error** (`ExpectedOutcome`, teruji di `tests/test_runner.rs`).
- [x] Keluarkan ringkasan pass/fail/skipped dan exit status deterministik (0 hanya jika semua lolos tanpa kegagalan) dalam format human-readable maupun `--json`.
- [x] Uji `flow test` terhadap file tes FlowCode sendiri (`tests/test_runner.rs`), termasuk kegagalan disengaja, error compile, isolasi filesystem, default-deny `sys.run`, filter/JSON, dan paritas `vm` vs `interp`.
### 3E — Protokol Debug & Debugger Interaktif Mandiri (`flow debug`)

- [x] Gunakan metadata sumber/debug stabil pada artefak `.flowc` (`FunctionCode.local_names`, `spans`, `instructions` di `src/artifact.rs`) untuk pemetaan instruction pointer ke file, baris/kolom, nama fungsi, dan nama/nilai lokal.
- [x] Tambahkan opsi build dengan/tanpa simbol debug (`--debug` default, `--release` / `--strip-debug` di `flow build` dan `flow app build` lewat `artifact::strip_debug_info`/`strip_debug_bytes`, dengan fallback `_localN` di `flow debug`).
- [x] Integrasikan fondasi stack frame runtime (`vm::run_traced`, `debugger::format_stack_trace`) pada `flow exec` dan `flow debug` (fondasi inventaris `#221`; API bahasa `#221` tetap deferred).
- [x] Definisikan protokol kontrol debug berbasis baris interaktif dan `--json` (`src/debugger.rs`) agar siap dipakai integrasi editor Fase 5B.
- [x] Implementasikan kontrol eksekusi pada `BytecodeV1` VM: breakpoint baris, `file:line`, dan fungsi (sekali per entry frame), `continue`, `step`, `next` (step-over), `out` (step-out), `delete`, dan `quit`/`abort`.
- [x] Implementasikan inspeksi state: `backtrace` (call stack frames) dan `locals [frame]` memakai representasi `debug.format` stabil.
- [x] Tambahkan acceptance tests debugger (`tests/debugger.rs`): breakpoint fungsi, stepping/step-over, protokol `--json`, inspeksi lokal & backtrace, stack trace runtime error bersarang, dan sesi CLI `flow debug` pada artefak `.flowc`.
### 3F — Bootstrap Berjenjang & Self-Hosting

- [x] Evaluasi, implementasikan, dan verifikasi prasyarat Stage 1: `fs.write_bytes`, `enum` + exhaustive `match` minimal (`#015`, `#007`) dengan dual codec `.flowc` v1/v2, serta helper bitwise `math.bit_xor`/`math.bit_and`/`math.shr_u` (lihat [SELF_HOSTING_PLAN.md](./SELF_HOSTING_PLAN.md) & [TEST_RESULTS.md](./TEST_RESULTS.md)).
- [x] Rancang cakupan bahasa minimal untuk compiler self-hosted (lexer, parser, modules, checker/IR, backend, CLI) dan petakan celah terhadap Safe Core v1 di [SELF_HOSTING_PLAN.md](./SELF_HOSTING_PLAN.md).
- [x] **Stage 0 → Stage 1**: compiler bootstrap host (Rust) membangun `stage1.flowc` dari `compiler_fc/main.flow` (`tests/stage1_compiler.rs`, parity 11/11 Phase 1 dan 48/48 Phase 2 contoh top-level; `#Enum`/`match`, multi-modul, `.flowc v2`, dan kolom diagnostik eksak masih terbuka).
- [x] **Stage 1 → Stage 2**: Stage 1 mengompilasi ulang dirinya sendiri menjadi Stage 2 di VM FlowCode tanpa memanggil `rustc` (`tests/stage1_compiler.rs::self_hosting_stage1_to_stage2_to_stage3_fixed_point`, profil release, budget `25_000_000`).
- [x] Bandingkan hasil Stage 2 vs Stage 3: byte-for-byte identik (`stage2.flowc == stage3.flowc`) pada subset self-hosting core (lihat [TEST_RESULTS.md](./TEST_RESULTS.md)).
- [x] Dokumentasikan dependensi bootstrap minimum dan rencana pengurangan ketergantungan host di [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md) dan [SELF_HOSTING_PLAN.md](./SELF_HOSTING_PLAN.md).
### 4A — Pemisahan Library Runtime & ABI Embedding Stabil

- [x] Orkestrasi `flow run`, REPL (`src/repl.rs`), dan `test_runner` (`src/test_runner.rs`) sudah disatukan melalui `FlowEngine` (`from_checked_project`, `from_checked_project_with_runtime_process_gate`, `run_checked_interpreter`), sejajar dengan `flow exec`, `flow debug`, dan `flow app` (`tests/cli.rs`, `tests/repl.rs`, `tests/test_runner.rs`, `tests/embed.rs`, `tests/modules.rs` lulus).
- [x] Rancang API embedding bertipe dan berversi (`src/embed.rs`, `EMBED_API_VERSION = 1`): `FlowEngine::from_artifact_bytes`, `from_source_file`, `from_manifest`, `required_capabilities`, `exported_functions`, `call` dengan `EmbedValue` DTO, `call_main`, dan `HostOutput`/`EmbedError` terstruktur.
- [x] Tetapkan kontrak eksplisit untuk ownership, thread-safety (`Send`), cooperative cancellation (`CancelHandle` lintas thread), step budget per pemanggilan, dan batas error terstruktur (`EmbedError` + `EmbedStackFrame`); callback host->FlowCode re-entrant dua arah di luar `call` belum diaktifkan.
- [x] Pastikan AST, `Value`, struct Rust privat, dan layout memori internal **tidak** diekspos sebagai ABI publik (`FlowEngine` opaque handle + `EmbedValue` DTO).
### 4B — Capability Bridge & Isolasi Host

- [x] Rancang capability bridge berbasis default-deny (`HostCapabilities::deny_all` + interseksi batas atas manifest `AppManifest.capabilities`) untuk `filesystem`, `process`, `stdin`, `stdout`, `stderr`, `clock`, dan `cli_args`.
- [x] Sediakan injeksi stream I/O terpisah (`HostOutput { stdout, stderr }`, stdin terisolasi per panggilan), batas langkah/budget eksekusi (`with_step_budget`), dan pembatalan terstruktur (`CancelHandle`) agar thread UI tidak macet.
- [x] Uji skenario penolakan izin (`CapabilityDenied`), loop melampaui budget (`BudgetExceeded`), pembatalan lintas thread (`Cancelled`), dan kegagalan runtime dengan stack trace tanpa panic (`tests/embed.rs`).
### 4C — Integrasi Host Rust + Slint & Format Proyek Aplikasi

- [x] Definisikan format project/manifest aplikasi FlowCode untuk Flowork OS (`AppManifest` di `src/embed.rs`, subset `flowapp.toml`: `name`, `version`, `entry`, `ui`, `capabilities`) dengan path confinement terhadap traversal/absolute path.
- [x] Sediakan workflow developer terpadu untuk `check`, `run`, `build` (`--debug`/`--release`), `test`, dan `debug` aplikasi manifest FlowCode (`flowapp.toml`) lewat CLI `flow app <subcommand>` (`tests/embed.rs`). Kompilasi/run jendela Slint native tetap memerlukan crate host Rust eksternal yang bergantung pada `slint`.
### 4D — Aplikasi Contoh End-to-End & Gerbang Keluar Fase 4

- [x] Sediakan contoh aplikasi logika + skema UI Slint end-to-end (`examples/phase4/task_counter/`: `flowapp.toml`, `main.flow`, `ui/app.slint`, `README.md`) di mana logika state bisnis ditulis dalam FlowCode dan diverifikasi headlessly lewat `FlowEngine::from_manifest`.
### 5A — Target ABI, Format Paket, Manifest, & Reproducible Build

- [x] Definisikan target ABI, OS, arsitektur CPU, versi runtime, dan kebijakan kompatibilitas maju/mundur aplikasi Flowork OS di [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md).
- [x] Rancang & implementasikan format paket deterministik `.flowpkg` (`FLPK` v1, `src/package.rs`, `flow pkg pack/verify/info/diff`): metadata, aset UI opsional, pengurutan kanonis, checksum FNV-1a per-file & payload, dan tanpa timestamp/absolute path (tanda tangan kriptografis masih terbuka).
- [x] Uji skenario upgrade/downgrade paket, eskalasi kapabilitas, ketidakcocokan versi runtime ABI, dan deteksi paket rusak/dimodifikasi (`tests/package.rs`).
### 5B — DevTools & Integrasi Editor (`editors/vscode`)

- [x] Implementasikan server LSP zero-dependency (`src/lsp.rs`, `flow lsp`) dengan diagnostics real-time (error + warning), formatting, document symbols, go-to-definition, hover, dan autocomplete (`textDocument/completion` untuk keyword, stdlib, fungsi lokal, struct, enum, dan varian; `tests/lsp.rs`); ekstensi TypeScript penuh masih terbuka.
- [x] Daftarkan integrasi perintah `flowcode lsp`, `flowcode fmt`, `flowcode test`, dan `flowcode debug --json` di `editors/vscode/package.json`.
- [x] Sediakan template proyek baru (`flow new cli <dir>` dan `flow new app <dir>`) beserta README alur run/test/build/pack (diverifikasi end-to-end di `tests/package.rs`).
### 6A — Portabilitas Stdlib & Keputusan Target Web

- [x] Pisahkan secara eksplisit klasifikasi stdlib portabel murni dari layanan spesifik OS lewat `CapabilitySet::is_pure_portable` dan `CapabilitySet::is_portable_std_call` di `src/ir.rs` (diuji di `tests/roadmap_hardening.rs`).
### 6B — Target WebAssembly & Aplikasi Web Contoh

- [x] Bangun target WebAssembly untuk runtime/VM (`examples/wasm/`, crate `cdylib` terpisah agar `Cargo.toml` inti tetap zero-dependency; `1.113.804` byte `release`) dengan batas memori linear/step, penangkapan stdout/stderr di memori, dan penolakan kapabilitas OS/host eksplisit (`CapabilityDenied`); diverifikasi di Node.js v22 (`node FLOW-CODE/examples/wasm/run.mjs`).
### 6C — Kontrak FFI Produk & Stabilitas ABI

- [x] Tetapkan spesifikasi ABI FFI berversi v1 (`FLOW_FFI_ABI_VERSION = 1`) di [FFI_ABI_V1.md](./FFI_ABI_V1.md) dan header C11 [ffi-c/flowcode_ffi.h](./ffi-c/flowcode_ffi.h) (lolos `gcc -std=c11 -fsyntax-only -Wall -Wextra -Wpedantic`).
- [x] Ekspos FFI hanya melalui handle opaque (`FlowEngineHandle`) dan tipe ABI stabil (`FlowCStatus`, `FlowCBuffer`) di `src/ffi.rs` dengan tes lintas boundary NULL/UTF-8/artefak rusak/penolakan kapabilitas (`tests/ffi.rs`), lolos `cargo clippy --all-targets -- -D warnings` (0 warnings); sanitasi memori (ASan/Valgrind) tetap terbuka.
### 7A — Ekspansi Backend Native (`native_x64`) menuju Cakupan Compiler

- [x] Tetapkan spesifikasi ABI internal native x86-64 (calling convention, stack alignment, layout nilai `int`/`bool`/`unit`/`string`/`struct`/`enum`, arena `sys_mmap`, dan aturan trap overflow/div0 tanpa runtime Rust) di [NATIVE_ABI_V1.md](./NATIVE_ABI_V1.md).
- [x] Runtime mini freestanding cakupan compiler (tanpa `libc` dan tanpa Rust std): arena bump allocator berbasis `sys_mmap` (`_rt_alloc`), string/text (`byte_length`/`is_empty`/`append`/`starts_with`/`ends_with`/`contains`/`find`/`trim` [ASCII]/`bytes`/`split`/`replace`/`remove` [UTF-8]/`remove_last` [UTF-8]), `list<T>` (`count`/`add` [O(1)-amortized immutable `[cap, filled_len]` prefix]/`at`/`last`/`remove_last`/`extend`/`flatten`/`contains`/`clear`, `loop each`), `map<string, T>` immutable terurut (`map_new`/`put`/`get`/`get_or`/`contains_key`/`count`/`clear`), `Option`/`Result` (`unwrap`/`is_some`/`is_none`/`is_ok`/`is_err`, lazy `| fallback`), `convert.to_str`/`to_int`, `fs.read`/`read_bytes`/`write`/`write_bytes`, `debug.fail`, serta emisi helper berbasis kapabilitas & `UsedHelpers`.
- [x] Perluas emitter machine code (`src/native_x64.rs`) untuk cakupan compiler Batch 1–4: mampu mengompilasi langsung `compiler_fc/main.flow` (5.212 baris) ke ELF64 standalone W^X (`158.883` B) yang mem-build dirinya sendiri menjadi `.flowc` (`318.150` B dalam `215 ms`), serta mengompilasi `compiler_fc/native_x64.flow` ke `114.038` B (`flow_emit_x64`).
- [x] Tambahkan differential test suite native ELF64 vs `BytecodeV1` VM (18/18 tes di `tests/native_x64.rs` mencakup string, stderr, struct, recursive enum/match, bitwise/`wrapping_mul`, `list` helpers termasuk immutability branching/`remove_last` + `add`, `loop each`, `Option`/`Result`/predicates/fallback, `map` immutability, `FormatString`, `convert.to_str`/`to_int` edge cases, `text.*` helpers termasuk UTF-8 scalar `split`/`remove`/`remove_last`, `collections.contains`/`flatten`, `debug.fail`, `sys.args`, `fs.read`/`read_bytes`/`write`/`write_bytes`, W^X segment, overflow/div0, self-compile `compiler_fc/main.flow`, serta pipeline nol-Rust Slice 1 & Slice 2 termasuk `examples/phase1/11-task-summary.flow`).
- [x] Pertahankan klaim keamanan secara jujur: W^X segment (`PF_R|PF_X` + `PF_R|PF_W`), trap bounds/overflow/div0 eksplisit, dan peringatan non-sandbox sudah didokumentasikan di [NATIVE_ABI_V1.md](./NATIVE_ABI_V1.md) dan diuji di `tests/native_x64.rs`.
### 7B — Compiler Self-Hosted Native (`compiler_fc/` → Native ELF64)

- [x] **Slice 1 emitter x86-64 murni FlowCode (`compiler_fc/native_x64.flow`):** dikompilasi menjadi binary standalone W^X `flow_emit_x64`, membaca artefak `.flowc` v1/v2 lewat `fs.read_bytes`, memverifikasi magic/versi/ABI/checksum FNV-1a, dan memancarkan ELF64 W^X langsung tanpa `rustc`/`libc`/`ld`/VM Rust (teruji penuh: `app.flow` → `flowc_native` → `app.flowc` → `flow_emit_x64` → `app` `4.662` B, paritas stdout/stderr vs interpreter & VM, serta trap `division by zero` exit `1` di `tests/native_x64.rs`).
- [x] **Slice 2 emitter x86-64 murni FlowCode (`compiler_fc/native_x64.flow` `114.038` B):** arena bump `sys_mmap` 1 MiB, frame loop 3-qword (`24` B), `#Struct` ctor & `GetField`, `MakeList` + `collections.add` (O(1)-amortized immutable `[cap, filled_len]` prefix)/`at`/`last`/`remove_last`/`clear`/`count`, `loop each` (`stop`/`next`/list kosong), `Option`/`Result` (`unwrap`/`is_some`/`is_none`/`is_ok`/`is_err`, `Propagate`, `BindError`, lazy `| fallback` dengan merge tipe lompatan maju), `FormatString` (deskriptor tabel string + `"true"`/`"false"`/`""`), `text.append`, dan `convert.to_str`. Teruji nol-Rust penuh: `examples/phase1/11-task-summary.flow` (`3.361` B), fitur Slice 2 (`5.897` B, paritas eksak vs interp & VM), serta trap unwrap `None` exit `1`.
- [x] **Slice 3 & Slice 4 emitter x86-64 murni FlowCode (`compiler_fc/native_x64.flow` `241.657` B dari Stage 1 Rust, `263.133` B hasil self-compile Stage 2/3):** menambahkan `MakeMap` (`tag == 6`), `collections.{map_new,put,get,get_or,contains_key,extend,flatten,contains}`, `text.{starts_with,ends_with,contains,find,trim,bytes,split,replace,remove_last,remove}`, `convert.to_int`, penyimpanan `argc`/`argv` di `_start` (`.bss+16`/`+24`), `sys.args`, `fs.{read,read_bytes,write,write_bytes}` (`O_NOFOLLOW`), optimasi patcher `list<int>` ter-pack O(P log P + N) (merge sort iteratif stabil + dedup + merge pass), serta pemeriksaan tipe string kedua sisi (`lbase == 3 or rbase == 3`) untuk parameter tanpa anotasi tipe di `.flowc`. Teruji nol-Rust penuh: `slice3_features` (`14.556` B), `makemap` (`9.155` B), dan `slice4` `sys.args`+`fs` (`9.840` B).
### 7C — Native Fixed-Point Bootstrap & Penghapusan Stage 0 Rust

- [x] **Bootstrap terakhir dari Rust (Stage 0 → Native Stage 1):** kompilasi `compiler_fc/main.flow` (`flowc_native_1`, `174.607` B) dan `compiler_fc/native_x64.flow` (`flow_emit_x64_1`, `244.933` B) ke ELF64 mandiri W^X (nol dependensi `rustc`/`libc`/library Rust).
- [x] **Self-compile native (Native Stage 1 → Stage 2 → Stage 3):** diuji otomatis di `tests/native_x64.rs::native_x64_fase7c_native_fixed_point_zero_rust` dengan environment bersih (`env_clear()`, `PATH=/usr/bin:/bin`, tanpa `rustc`/`cargo`/`$HOME/.cargo`): `flowc_native_1`+`flow_emit_x64_1` membangun Stage 2 (`main_2.flowc` `363 ms` `352.474` B, `flowc_native_2` `584 ms` `186.267` B, `emit_2.flowc` `274 ms` `465.945` B, `flow_emit_x64_2` `348 ms` `266.748` B), lalu Stage 2 membangun Stage 3 (`main_3.flowc` `375 ms`, `flowc_native_3` `541 ms` `186.267` B, `emit_3.flowc` `297 ms`, `flow_emit_x64_3` `385 ms` `266.748` B).
- [x] Verifikasi **native fixed point**: `main_2.flowc == main_3.flowc`, `emit_2.flowc == emit_3.flowc`, **`flowc_native_2 == flowc_native_3`** (`186.267` B, identik byte-for-byte), dan **`flow_emit_x64_2 == flow_emit_x64_3`** (`266.748` B, identik byte-for-byte).
### Gerbang Keluar (Exit Gate) Fase 7

- [x] Binary compiler `flowc-native` dapat membangun ulang dirinya sendiri secara deterministik (`stage2 == stage3`) di environment bersih tanpa Rust/Cargo (`env -i PATH=/usr/bin:/bin`: `flowc_native_2 == flowc_native_3` `224.698` B, `flow_emit_x64_2 == flow_emit_x64_3` `775.429` B; `emit_2/3.flowc` `1.371.393` B; SHA-256 tercatat di [SELF_HOSTING_PLAN.md](./SELF_HOSTING_PLAN.md)).
- [x] Fase 7A — 6 syscall filesystem native Linux x86-64 di `compiler_fc/native_x64.flow`: `fs.read_dir` (`getdents64`, skip `.`/`..`, validasi UTF-8 ketat, urut leksikografis, multi-buffer >250 entri), `fs.create_dir_all` (`mkdir` rekursif, idempoten, `stat` verifikasi direktori), `fs.remove` (`unlink`), `fs.rename` (`rename`), `fs.copy` (reuse `rt_fs_read` + `rt_fs_write_raw` dengan `O_NOFOLLOW`), dan `fs.remove_dir_all` (`lstat` + `openat O_DIRECTORY|O_NOFOLLOW` + tutup fd sebelum rekursi + `unlink`/`rmdir`, menolak symlink top-level dan tidak mengikuti symlink internal). Terverifikasi di `tests/native_x64.rs::native_x64_fase7a_fs_syscalls_zero_rust`.
- [x] Fase 7A — **Alignment urutan argumen `fs.write(content, path)`:** `src/native_x64.rs`, `compiler_fc/native_x64.flow`, dan 3 tes di `tests/native_x64.rs` diselaraskan ke urutan kanonis `(content, path)` sesuai `src/runtime.rs` & [FLOWCODE_V1_SPEC.md](./FLOWCODE_V1_SPEC.md) (`tests/native_x64.rs`: `25/25` lulus).
- [x] Fase 7A — **Native `sys.run(list<string>) -> Result<ProcessOutput, #ProcessError>`** di `compiler_fc/main.flow` (built-in struct `ProcessOutput` id `2`, pelacakan `last_is_proc`) & `compiler_fc/native_x64.flow` (`emit_rt_sys_run` + `emit_sys_run_poll_branch`): pipe stdout/stderr didrain dengan `sys_poll` anti-deadlock, `sys_pipe2(..., O_CLOEXEC)` untuk mendeteksi gagal `execve`, `envp` minimal bersih (`PATH=/usr/bin:/bin`, rahasia environment tidak bocor), dan `sys_wait4` retry `-EINTR`. Terverifikasi paritas eksak vs VM Rust (`--allow-process`) dan stress test `123,000` B stdout + `123,000` B stderr tanpa deadlock.
- [x] Fase 7B — **Kolom sumber eksak (`line:col`)** di `compiler_fc/main.flow` (`all_op_col`, `cur_indent * 4 + 1 -> cur_col`) terverifikasi cocok dengan span bytecode Rust (`(2,5)`, `(3,5)`, `(4,9)`, `(5,13)`, `(6,9)`, `(7,13)`, `(8,5)`, `(9,1)`, `(10,5)`). Prefix `file:line:col:` pada `debug.print` tetap terbuka di [ROADMAP.md](./ROADMAP.md).
- [x] Fase 7B — **Binary CLI native tunggal `flowc`** (`scripts/gen-flowc.py` menggabungkan `main.flow` + `native_x64.flow` → `compiler_fc/flowc.flow` `1,259,029` B, `162` fungsi compiler): mendukung `build <in.flow> -o <out> [--native]`, `check <in.flow>`, `emit <in.flowc> <out_elf>`, dan `<in.flow> <out.flowc>` tanpa `scripts/flowc-native.sh` (flag `--native`/`emit` menandai ELF `+x` lewat `sys.run` `/bin/chmod` dengan fallback `/usr/bin/chmod`). **Fixed point terverifikasi:** `flowc_2b == flowc_3b` (`1,015,468` B, SHA-256 `25c7b4c2b31738e526bcf1146e73932324ee9781a4d7fe2a17439625e652330b`); juga mengompilasi ulang split `main.flow`/`native_x64.flow` dengan fixed point identik (`main_2/3.flowc` `407,248` B, `emit_2/3.flowc` `1,431,712` B, `flowc_native_2/3` `234,241` B, `flow_emit_x64_2/3` `810,364` B). Catatan: `flowc` melampaui batas sumber `1,048,576` B milik binary Rust namun berhasil di-self-host penuh oleh `flowc` native.
- [x] Fase 7B — **Test runner native `flow_test`** (`compiler_fc/flow_test.flow`, dikompilasi zero-Rust menjadi ELF64 `37,212` B, SHA-256 `1f05fdfdfa1662fe5fc20656d483386b721f630c82592748e2f0329e9eac97f9`; rebuild terbaru `38,505` B, SHA-256 `ecea94a03f6ea30fb56408f1a1b399d1b0a0ec0e11612e8dd5321c4920bc0594`): discovery `test_*.flow` / `*_test.flow` via `fs.read_dir`, isolasi direktori sementara via `fs.create_dir_all`/`fs.remove_dir_all`, eksekusi lewat `sys.run` ke `flowc`, output human & `--json` valid, serta exit code `0`/`1`. Terverifikasi pada file lulus tunggal (`rc=0`), direktori campuran (`rc=1`, human & JSON valid), dan direktori kosong (`rc=1`).
- [x] Fase 7B — **Native `io.ask()` & `io.read_exact(n)` (`compiler_fc/native_x64.flow`)**: `io.ask` membaca baris dari `stdin` (`fd=0`) memakai buffer `mmap`/`munmap`/`trim` yang dapat direclaim, menghapus `\r` opsional, menangani `-EINTR`, mengembalikan `Ok(string)` atau `Err(#IoError("end of input"))` — terverifikasi **byte-for-byte parity vs `flowcode run --no-warnings`** (`\r\n`, `\n`, EOF, baris tanpa newline, dan baris tunggal `100,000` B). `io.read_exact(n: int)` (ekstensi native untuk framing `Content-Length` LSP, batas 16 MiB) terverifikasi untuk `0` B (`Ok("")`), `5` B (`Ok("ABCDE")`), dan EOF parsial (`Err`).
- [x] Fase 7B — **Inspector, disassembler, VM runner & debugger native `flow_debug`** (`compiler_fc/flow_debug.flow`, dikompilasi zero-Rust menjadi ELF64 `106,235` B, SHA-256 `f869ff065e8f637200a79da9a8bcad069eb2f7fb89078a083720d509b1868f4b`): mode `info` (validasi FNV-1a64 checksum, magic `FLWC`, versi `1`/`2`, ABI `1`; checksum rusak ditolak), `disasm` (opcode + `[src:line:col]`), `run` (parity eksak stdout vs `flowcode run --no-warnings`), dan `debug` (`--cmd`, `--json` 5 event JSON valid, serta interaktif lewat `io.ask`: `b`/`d`/`c`/`s`/`n`/`o`/`bt`/`locals`/`q`/`h`). Catatan batas jujur: VM native mencakup subset opcode inti (`1..4`, `8..19`, `22`) dan stdlib dasar (`io.show`, `io.show_error`, `io.write`, `io.flush`, `convert.to_str`, `text.append`/`byte_length`/`is_empty`, `debug.fail`/`assert`/`print`); opcode lain berhenti eksplisit dengan error jujur.
- [x] Fase 7B — **Server LSP stdio native `flow_lsp`** (`compiler_fc/flow_lsp.flow`, dikompilasi zero-Rust menjadi ELF64 `79,571` B, SHA-256 `c647a99448483655cab64a9f78f624bf0e57269138c1e4287c01dda1fb11eb9c`): protokol JSON-RPC 2.0 `Content-Length` nyata di atas `io.ask` + `io.read_exact` + `io.write` + `io.flush`, lulus **13/13 pengujian klien Python nyata** (`initialize`, `initialized`, `didOpen` valid, `documentSymbol`, `hover`, `definition`, `completion`, `didChange` error indentasi & unknown var via `<flowc> check`, `formatting` 4-spasi eksak, `didClose`, `shutdown` + `exit` `rc=0`, dan `exit` sebelum `shutdown` `rc=1`). Catatan jujur: memakai helper byte-wise `@str_eq` untuk menghindari perbandingan pointer pada nilai string dinamis di `native_x64.flow`, dan diagnostik memanggil `<flowc> check` (bila flag `--flowc` diberikan).

## 138 Entri Inventaris yang Sudah Selesai (`SUPPORTED` + `IMPL-DETAIL`)

- [x] `SUPPORTED` 001 — Mendeklarasikan fungsi (`@name` dengan parameter bertipe)
- [x] `SUPPORTED` 002 — Membuat variabel (immutable secara default; `-> name`)
- [x] `SUPPORTED` 003 — Membuat variabel atau referensi bisa diubah (mutable; `-> set name`)
- [x] `SUPPORTED` 006 — Percabangan kondisi (`yes ->` dan opsional `no ->`)
- [x] `SUPPORTED` 007 — Pattern matching (Phase 3F bootstrap subset: exhaustive `expr -> match` untuk user-defined `#Enum` dengan payload posisional & wildcard `_` terverifikasi di interpreter + IR + `.flowc` v2 VM; guard/nested pattern/pattern pada `Option`/`Result` belum didukung)
- [x] `SUPPORTED` 008 — Perulangan tak terbatas (`loop true`, dibatasi execution-step limit)
- [x] `SUPPORTED` 009 — Perulangan selama kondisi bernilai true (`loop bool`)
- [x] `SUPPORTED` 010 — Perulangan untuk menelusuri iterator/koleksi (`collection -> loop item`)
- [x] `SUPPORTED` 012 — Melompati sisa iterasi saat ini dan lanjut ke iterasi berikutnya (`next`)
- [x] `SUPPORTED` 013 — Mengembalikan nilai dari fungsi lebih awal (`back`)
- [x] `SUPPORTED` 014 — Mendefinisikan tipe data kustom berbasis field (`#Struct`)
- [x] `SUPPORTED` 015 — Mendefinisikan tipe data dengan beberapa varian pilihan (Phase 3F bootstrap subset: `#Enum` unit & payload posisional rekursif + `Enum.Variant` + `EmbedValue::Enum` + dual `.flowc` v1/v2 codec + anotasi tipe lintas modul `#mod.Enum`/`#mod.Struct` terverifikasi; konstruksi `mod.Enum.Variant` lintas modul belum diimplementasikan)
- [x] `SUPPORTED` 021 — Mengimpor item/modul ke dalam scope saat ini (`use module`)
- [x] `SUPPORTED` 022 — Membuat item bisa diakses dari luar modul (public; nama `_` tetap private)
- [x] `SUPPORTED` 024 — Melakukan konversi tipe data primitif (`convert.to_int`, `convert.to_float`) atau mengganti nama module import (`use name as alias`)
- [x] `SUPPORTED` 031 — Cetak teks ke stdout dengan/tanpa newline (`io.write(string)` dan `io.show(value)`)
- [x] `SUPPORTED` 032 — Cetak pesan ke stderr terpisah (`io.show_error(string)`)
- [x] `SUPPORTED` 035 — Membuat daftar/array dinamis dengan isi awal secara instan (`[value, ...]`)
- [x] `SUPPORTED` 036 — Mencetak nilai dengan lokasi proyek, baris, dan kolom melalui `debug.print(value)` ke stderr tanpa mencampur stdout
- [x] `SUPPORTED` 037 — Menghentikan eksekusi FlowCode dengan pesan error (`debug.fail(string)`; host Rust tetap berjalan)
- [x] `SUPPORTED` 038 — Penanda fungsi belum selesai (`debug.todo`; berhenti dengan runtime error berlokasi sumber)
- [x] `SUPPORTED` 039 — Penanda bagian yang belum diimplementasikan (`debug.unimplemented`; berhenti dengan runtime error berlokasi sumber)
- [x] `SUPPORTED` 040 — Penanda cabang yang tak mungkin dicapai (`debug.unreachable`; berhenti dengan runtime error berlokasi sumber)
- [x] `SUPPORTED` 041 — Memastikan kondisi boolean bernilai benar (`debug.assert`; gagal menghasilkan runtime error berlokasi sumber)
- [x] `SUPPORTED` 042 — Memastikan dua nilai sama / tidak sama (`==` / `!=`, structural equality)
- [x] `SUPPORTED` 044 — Mengecek target OS runtime (`sys.target_os`; mengembalikan target compile, bukan probe host)
- [x] `SUPPORTED` 048 — Mengembalikan nilai kosong jika terjadi overflow (tidak crash)
- [x] `SUPPORTED` 049 — Jika overflow, mentok di nilai maksimum/minimum tipe datanya
- [x] `SUPPORTED` 050 — Jika overflow, memutar balik ke nilai awal
- [x] `SUPPORTED` 051 — Nilai absolut (positif)
- [x] `SUPPORTED` 052 — Pangkat bilangan bulat / desimal
- [x] `SUPPORTED` 053 — Akar kuadrat / akar pangkat tiga (bilangan desimal)
- [x] `SUPPORTED` 054 — Pembulatan ke bawah, atas, terdekat, atau buang desimal
- [x] `SUPPORTED` 055 — Trigonometri (dalam radian)
- [x] `SUPPORTED` 056 — Nilai terkecil / terbesar
- [x] `SUPPORTED` 057 — Membatasi angka dalam rentang tertentu
- [x] `SUPPORTED` 058 — Cek apakah bilangan desimal bukan angka (NaN) atau tak hingga
- [x] `SUPPORTED` 059 — Cek jenis karakter (huruf, angka, atau keduanya)
- [x] `SUPPORTED` 060 — Cek apakah spasi, tab, atau newline
- [x] `SUPPORTED` 061 — Cek huruf besar atau kecil
- [x] `SUPPORTED` 062 — Mengubah karakter angka menjadi nilai numerik
- [x] `SUPPORTED` 063 — Membuat teks (string) baru
- [x] `SUPPORTED` 064 — Menambah karakter / teks di belakang
- [x] `SUPPORTED` 065 — Menghapus dan mengambil karakter terakhir
- [x] `SUPPORTED` 066 — Menyisipkan / menghapus karakter di indeks tertentu
- [x] `SUPPORTED` 067 — Mengosongkan isi teks (string)
- [x] `SUPPORTED` 068 — Mengganti semua kecocokan teks
- [x] `SUPPORTED` 069 — Panjang dalam byte / cek kosong
- [x] `SUPPORTED` 070 — Cek apakah mengandung subteks
- [x] `SUPPORTED` 071 — Cek awalan / akhiran teks
- [x] `SUPPORTED` 072 — Mencari indeks byte pertama dari kecocokan (nilai opsional)
- [x] `SUPPORTED` 073 — Hapus spasi di pinggir teks
- [x] `SUPPORTED` 074 — Memecah teks menjadi iterator
- [x] `SUPPORTED` 075 — Iterasi per karakter Unicode / per byte mentah
- [x] `SUPPORTED` 076 — Ubah kapitalisasi huruf
- [x] `SUPPORTED` 077 — Ubah teks jadi tipe data lain (misal bilangan bulat atau desimal)
- [x] `SUPPORTED` 078 — Buat daftar/array dinamis kosong / dengan kapasitas memori awal
- [x] `SUPPORTED` 079 — Tambah / ambil elemen paling belakang
- [x] `SUPPORTED` 080 — Sisip / hapus di indeks tertentu (menggeser elemen lain)
- [x] `SUPPORTED` 081 — Hapus di indeks tertentu dengan cepat (tukar dengan elemen terakhir)
- [x] `SUPPORTED` 082 — Akses elemen secara aman (nilai opsional)
- [x] `SUPPORTED` 083 — Info panjang & pengosongan
- [x] `SUPPORTED` 084 — Cek keberadaan nilai
- [x] `SUPPORTED` 085 — Mengurutkan / membalik urutan
- [x] `SUPPORTED` 086 — Menghapus duplikat yang bersebelahan
- [x] `SUPPORTED` 087 — Hanya mempertahankan elemen yang memenuhi kondisi (named predicate callback: `| filter call predicate args...`; menjaga urutan list, tanpa closure)
- [x] `SUPPORTED` 088 — Menggabungkan isi koleksi lain
- [x] `SUPPORTED` 089 — Buat struktur key-value (map) kosong (versi terurut otomatis)
- [x] `SUPPORTED` 090 — Tambah atau timpa pasangan key-value
- [x] `SUPPORTED` 092 — Hapus berdasarkan key
- [x] `SUPPORTED` 093 — Cek keberadaan key
- [x] `SUPPORTED` 094 — Ambil value jika ada, atau masukkan nilai default jika belum
- [x] `SUPPORTED` 095 — Iterasi key, value, atau keduanya
- [x] `SUPPORTED` 096 — Tambah, hapus, dan cek data unik (`Set<int|string>` dan struct orderable; operasi immutable)
- [x] `SUPPORTED` 097 — Operasi himpunan (gabungan, irisan, selisih; `Set<int|string>` dan struct orderable)
- [x] `SUPPORTED` 098 — Tambah elemen dari depan / belakang antrean
- [x] `SUPPORTED` 099 — Ambil elemen dari depan / belakang antrean
- [x] `SUPPORTED` 100 — Priority Queue (selalu mengeluarkan elemen terbesar dulu)
- [x] `SUPPORTED` 102 — Mengubah setiap elemen (named function callback: `| map call function args...`; mempertahankan urutan hasil)
- [x] `SUPPORTED` 103 — Menyaring elemen yang lolos kondisi (named predicate callback: `| filter call predicate args...`; lihat juga #087)
- [x] `SUPPORTED` 104 — Gabungan penyaringan dan transformasi menggunakan nilai opsional (`| filter_map call function args...`, menerima `Option<T>`)
- [x] `SUPPORTED` 105 — Meratakan koleksi bersarang menjadi satu tingkat (`collections.flatten(list<list<T>>) -> list<T>`, mempertahankan urutan)
- [x] `SUPPORTED` 108 — Menyambung dua list secara eager melalui `collections.extend(list<T>, list<T>)`; bukan iterator lazy
- [x] `SUPPORTED` 109 — Ambil n elemen pertama / lewati n elemen pertama
- [x] `SUPPORTED` 110 — Membalik arah iterasi melalui `collections.reverse` lalu loop
- [x] `SUPPORTED` 113 — Menjalankan aksi pada setiap elemen (`| for_each call action`; callback unit, berurutan, tanpa closure)
- [x] `SUPPORTED` 114 — Mengakumulasi list berurutan melalui `| fold call reducer initial args...`; seed dan argumen sekali, reducer bertipe sama, list kosong mengembalikan seed
- [x] `SUPPORTED` 115 — Total jumlah, hasil kali, atau banyak elemen
- [x] `SUPPORTED` 116 — Mencari nilai terkecil / terbesar
- [x] `SUPPORTED` 117 — Mencari elemen pertama / indeks pertama yang cocok
- [x] `SUPPORTED` 118 — Cek apakah minimal satu / semua elemen cocok (agregasi `list<bool>`; predicate callback deferred)
- [x] `SUPPORTED` 119 — Ambil nilai langsung (berhenti paksa/error fatal jika kosong atau error)
- [x] `SUPPORTED` 120 — Ambil nilai langsung dengan pesan error fatal kustom jika gagal
- [x] `SUPPORTED` 121 — Ambil nilai, atau pakai default jika gagal
- [x] `SUPPORTED` 122 — Ambil nilai, atau jalankan fungsi alternatif jika gagal
- [x] `SUPPORTED` 123 — Pakai nilai default bawaan tipe data (primitif int/float/bool/string)
- [x] `SUPPORTED` 124 — Lanjut ambil isi jika berhasil/ada nilai, atau langsung keluar dari fungsi jika error/kosong
- [x] `SUPPORTED` 125 — Cek status keberadaan nilai atau error (boolean)
- [x] `SUPPORTED` 126 — Ubah nilai di dalam pembungkus opsional/hasil tanpa membongkarnya
- [x] `SUPPORTED` 127 — Ubah tipe error di dalam hasil operasi ber-error
- [x] `SUPPORTED` 128 — Merangkai operasi yang juga mengembalikan nilai opsional atau hasil ber-error
- [x] `SUPPORTED` 129 — Mengubah hasil operasi ber-error menjadi nilai opsional (membuang detail error)
- [x] `SUPPORTED` 130 — Mengubah nilai opsional menjadi hasil operasi ber-error
- [x] `SUPPORTED` 132 — Baca seluruh file menjadi teks atau kumpulan byte
- [x] `SUPPORTED` 133 — Buat atau timpa file dengan data
- [x] `SUPPORTED` 134 — Salin / pindah & ganti nama file
- [x] `SUPPORTED` 135 — Hapus file / hapus folder beserta isinya
- [x] `SUPPORTED` 136 — Buat folder (beserta folder induknya)
- [x] `SUPPORTED` 137 — Membaca daftar isi direktori
- [x] `SUPPORTED` 138 — Cek ukuran file, izin akses, waktu modifikasi
- [x] `SUPPORTED` 142 — Baca input keyboard dari terminal
- [x] `SUPPORTED` 143 — Paksa cetak buffer terminal sekarang juga (`io.flush`)
- [x] `SUPPORTED` 145 — Cek keberadaan & jenis path (`fs.exists`, `fs.is_file`, `fs.is_dir`)
- [x] `SUPPORTED` 146 — Menggabungkan path sesuai pemisah OS (`fs.join`)
- [x] `SUPPORTED` 147 — Ambil folder induk, nama file, atau ekstensi (`fs.parent`, `fs.file_name`, `fs.extension`)
- [x] `SUPPORTED` 149 — Konversi standar antar tipe data (`convert.to_str`, `convert.int_to_float`, dan `convert.float_to_int`; konversi float memotong ke arah nol dan mengembalikan `RangeError` bila di luar rentang)
- [x] `SUPPORTED` 150 — Konversi yang bisa gagal (mengembalikan hasil operasi ber-error) (`convert.to_int`, `convert.to_float`)
- [x] `IMPL-DETAIL` 161 — Clone on Write (hanya clone memori jika data diubah) (didukung internal untuk map immutable melalui Arc::make_mut)
- [x] `SUPPORTED` 174 — Membaca argumen baris perintah (CLI) (`sys.args`, parsial: argumen UTF-8 setelah `--`)
- [x] `SUPPORTED` 180 — Mengambil waktu jam sistem (timestamp) (`sys.now`, Unix epoch milliseconds wall clock)
- [x] `SUPPORTED` 185 — Memungkinkan tipe data dicetak dalam format debug (`debug.format` menerima nilai FlowCode dan menghasilkan representasi stabil bertipe)
- [x] `SUPPORTED` 186 — Memungkinkan tipe data dicetak dalam format ramah-manusia (`io.show` menampilkan struct dengan nama field; string tetap raw dan `debug.format` terpisah)
- [x] `SUPPORTED` 187 — Mengaktifkan operator perbandingan == dan != (structural equality MVP)
- [x] `SUPPORTED` 188 — Mengaktifkan operator perbandingan urutan dan pengurutan (operator serta `collections.sort` mendukung struct dengan urutan leksikografis field declaration; tanpa comparator kustom)
- [x] `SUPPORTED` 189 — Memungkinkan tipe data dipakai sebagai key di map atau isi set (`Set<#T>` menerima struct yang field-nya mendukung structural ordering; map tetap ber-key string)
- [x] `SUPPORTED` 190 — Membuat nilai otomatis disalin (value-copy semantics untuk binding dan argumen fungsi; tidak ada move API atau jaminan deep-copy fisik)
- [x] `SUPPORTED` 196 — Otomatis menghasilkan implementasi perilaku standar (struct mendapat equality/debug/display otomatis, dan ordering struktural untuk field yang mendukungnya; tanpa syntax derive)
- [x] `SUPPORTED` 198 — Membungkam peringatan (warning) compiler (`flow check` dan `flow run --no-warnings`; error tetap ditampilkan)
- [x] `SUPPORTED` 200 — Memunculkan warning jika nilai kembalian fungsi diabaikan (warning untuk hasil fungsi user/stdlib yang dibuang langsung pada akhir statement)
- [x] `SUPPORTED` 201 — Menandai fungsi sebagai unit test (`#[test]` didukung di `parser.rs` & `flow test`, kompatibel dengan `@test_*`; lihat `tests/track_a_hardening.rs`)
- [x] `SUPPORTED` 204 — Memecah list menjadi potongan berukuran n (`collections.chunks`; hasil berupa list owned dan ukuran wajib positif)
- [x] `SUPPORTED` 205 — Menggeser jendela berukuran n elemen demi elemen (`collections.windows`; hasil berupa list owned)
- [x] `SUPPORTED` 206 — Membelah list menjadi dua di indeks tertentu (`collections.split_at`; indeks batas termasuk)
- [x] `SUPPORTED` 207 — Pencarian cepat O(log n) pada list terurut (`collections.binary_search`; int/string, indeks pertama)
- [x] `SUPPORTED` 208 — Menyalin seluruh elemen list (`collections.copy`; owned value copy, tanpa reference/slice)
- [x] `SUPPORTED` 209 — Mengisi list dengan satu nilai (`collections.fill`; panjang tetap, sumber immutable)
- [x] `SUPPORTED` 210 — Menggabungkan slice berisi teks menjadi satu teks (string) (`text.join`)
- [x] `SUPPORTED` 221 — Mengambil jejak tumpukan panggilan fungsi (stack trace) untuk debugging (`flow debug backtrace` dan structured frames pada error `flow exec`/`flow debug`; belum menjadi API bahasa)

## 2026-12-21 — Fase 7A Conservative Mark-Sweep GC & Fase 7D Initial Freestanding Emitter

- [x] **Fase 7A — General reclaiming allocator (`compiler_fc/native_x64.flow` → `@emit_rt_gc_alloc`):** conservative mark-sweep GC with 16-byte block headers, 12 segregated free lists (`<= 4096` B), immediate `sys_munmap` for dead large blocks (`> 4096` B), iterative heapsort + `O(log N)` binary-search interior-pointer lookup, non-recursive mark stack, and 256-byte `.bss`. Verified flat RSS (`12,364 KB` across `500k–2M` iterations of string churn; `11,732 KB` across `1,000 × 256 KiB` = `262 MiB` large allocations).
- [x] **Fase 7D (awal) — Pure-FlowCode `--freestanding` Multiboot2 ELF64 emitter (`compiler_fc/flow_freestanding.flow` + `examples/kernel/boot.flow`):** emits valid Multiboot2 ELF64 (`4,541` B, header `0xE85250D6`, checksum `0x17ADAF12`, 32→64-bit trampoline, `COM1 0x3F8` `"FloworkOS\n"`, VGA `0xB8000` `"FloworkOS"`, `cli`/`hlt`, zero Linux syscalls) and rejects hosted `use` / `syscall` directives. *(Live QEMU boot check remains open in `ROADMAP.md` pending `qemu-system-x86_64`.)*
- [x] **Snapshot test fix (`tests/native_x64.rs`):** aligned `48-debug-print.flow` stderr expectation with `<source:0>:5:5: [1, 2, 3]\n`. Full Rust verification clean (`25/25` `native_x64`, `0` clippy warnings, `fmt --check` pass).
- [x] **Persisted zero-Rust toolchain (`FLOW-CODE/bin/` + `SHA256SUMS`):** all 7 static W^X ELF64 binaries (`flow`, `flowc`, `flow_fmt`, `flow_test`, `flow_debug`, `flow_lsp`, `flow_freestanding`, `1,448,782` B total) built zero-Rust and persisted inside the workspace.
- [x] **Unified pure-FlowCode CLI (`compiler_fc/flow.flow` → `FLOW-CODE/bin/flow`):** replaces shell wrappers for daily `build`, `run` (incl. `-- <args...>`), `check`, `emit`, `fmt`, `test`, `debug`, `lsp`, `freestanding`, `version`. Fixed `fs.file_name` (`option<string>`) via `path_basename`, syntactic `ProcessOutput` chaining, and duplicate `--flowc` avoidance.
- [x] **Expanded `flow_debug` VM (`116,174` B):** added `text.{trim,starts_with,ends_with,contains,replace}` and `math.{wrapping_mul,bit_xor,bit_and,shr_u}` with verified VM-vs-native parity.
- [x] **Clean-env verification script (`FLOW-CODE/scripts/verify-zero-rust.sh`):** `11/11` checks pass under `env -i PATH=/usr/bin:/bin`.
- [x] **Stage 0 archival manifest (`FLOW-CODE/doc/STAGE0_ARCHIVE_MANIFEST.md`):** SHA-256 hashes for both zero-Rust `bin/` and historical Rust `src/` + `Cargo.toml`.
- [x] **Web workbench zero-Rust integration (`server.ts`, `src/`):** auto-restores `+x` on `FLOW-CODE/bin/*` and `target/release/flowcode`, reports `zeroRustReady` in `/api/info`, and executes `.flow` examples via `FLOW-CODE/bin/flow` by default (with `zero-rust` / `rust` engine toggle).
- [x] **Exit Gate Fase 7C / Fase 3 (zero-Rust differential & debugger parity):** aligned `unimplemented`/`unreachable` error text in `native_x64.flow` (`flowc_new2 == flowc_new3`, `1,082,526` B), expanded `flow_debug` VM with `Option`/`Result` opcodes `23..30`, `math.clamp`, `option.*`, and `result.*` (`132,244` B), and added `FLOW-CODE/scripts/conformance-zero-rust.py` (`61/61` RC+stdout+normalized error parity vs Stage 0 Rust, `15`-line VM-vs-native parity + interactive `bt`/`locals`, `221/138/5/78` matrix audit).
- [x] **`flow_debug` VM lists/structs/enums & `collections.*` (`151,757` B, SHA-256 `525b75840914cdea18608dbd6008342eec5c278c3aae64512de6332fdcc12d76`):** added arena pools, opcodes `5` (`MakeList`), `7` (`GetField`), `39..41` (`MakeEnum`/`GetEnumTag`/`GetEnumField`), `CallTarget::Struct`/`EnumVariant`, `vk == 4` list display, and `collections.{count,is_empty,at,first,last,add,remove_last}`. Verified VM-vs-native parity on `phase1/05-list.flow` (`tea`), `phase1/10-record.flow` (`Mira`), `phase3/01-enum-match.flow` (`27`), and `col_parity.flow`.
- [x] **`flow_freestanding` hardware I/O & `--flat` raw binary (`53,207` B, SHA-256 `b0dab367169fe259c053905e9806db7b30c6f6e06229fed6e57e44168206e597`):** added `port.in_u8`, `mmio.write_u8`/`u32`, `mmio.read_u8`/`u32`, `cpu.invlpg`/`nop`/`pause`, `--flat` output mode, and `examples/kernel/io_probe.flow` (`4,497` B ELF64 / `401` B flat, valid Multiboot2 checksum, `0` syscall bytes, verified via `objdump`).
- [x] **Expanded `conformance-zero-rust.py` & `SHA256SUMS` (`1,488,821` B total):** added VM parity checks for list/struct/enum/`collections.*`, `io_probe` ELF64+`--flat` check, and `256 KiB` large-object GC churn (`maxrss_kb=12652`). Both `conformance-zero-rust.py` (`PASS`) and `verify-zero-rust.sh` (`11/11` PASS) green under `env -i PATH=/usr/bin:/bin`.
- [x] **Fase 7C CLOSED — `LoopEach`/`Propagate`, `sys.now`, `--no-warnings`, `#[test]`, 138/138 conformance & Stage 0 Rust archival (`1,501,535` B total):**
  - `flow_debug` (`159,457` B, `85ade14f3739ea098a38d1f50f97dceada5fca6644447a283d89140acb3529e1`): added `LoopEachInit` (`20`), `LoopEachNext` (`21`), and `Propagate` (`31`) with exact VM-vs-native parity on `phase1/09-collection-loop.flow` and `prop_parity.flow`.
  - `flowc` (`1,084,772` B, `e09c63e08335e447989cfd3032d1a9bd34e71d79f432649ab6ad91159250c2c4`): added native `sys.now` (`SYS_clock_gettime`) and `check --no-warnings` (`flowc_new2 == flowc_new3`).
  - `flow_test` (`42,612` B, `18e1acf3ddab226b822b9ff88217810cb01e5b7b430f71cfea62fc30d9e4094d`): added `#[test]` discovery/wrapper generation when `@main` is absent.
  - `conformance-zero-rust.py`: `EXAMPLES_TOTAL=61 RC_STDOUT_OK=61 MSG_EXACT=61 RAW_EXACT=57`, `DEBUG_VM_PARITY=OK lines=15 extra_suites=6`, `SUPPORTED_138_CONFORMANCE=OK covered=138/138`, `GC_LARGE_256K=OK maxrss_kb=12180`.
  - Archived `Cargo.toml`, `Cargo.lock`, `src/`, and `target/release/flowcode` out of `FLOW-CODE/` root into `FLOW-CODE/archive/bootstrap-rust-stage0/` and `FLOW-CODE/archive/bootstrap-rust-stage0.tar.gz` (`258afe7563dbca8941caa7f9851ee951875686cb90551aba781f4ba221ddc57e`); updated `server.ts` fallback paths. (`git tag -a bootstrap-rust-stage0` deferred until connected to a Git repository.)
- [x] **Fase 5 (packaging core) — Native `flow_pkg` (`FLPK` v1, `58,907` B):** pure-FlowCode deterministic packager (`pack`, `inspect`, `verify`, `unpack`) wired into `flow pkg`. Zero timestamps, sorted relative paths, per-file & full-archive FNV-1a64 checksums, safe path traversal rejection, byte-identical unpack, and verified tamper rejection.
- [x] **Repository cleanup & standalone FlowCode identity:** removed superseded zombie files (`scripts/flowc-native.sh`, `compiler_fc/lexer.flow`), renamed verification scripts cleanly (`scripts/verify.sh`, `scripts/conformance.py`), moved root handoff/upload helpers into `FLOW-CODE/tools/upload/` so the root holds only the AI Studio workbench + single `FLOW-CODE/` folder, rewrote `FLOW-CODE/README.md` and `FLOW-CODE/doc/ROADMAP.md` (open items only, standalone FlowCode identity), and updated `FLOW-CODE/bin/flow` (`39,859` B, `flow 0.1.0 (self-hosted native x86-64 toolchain)`).



