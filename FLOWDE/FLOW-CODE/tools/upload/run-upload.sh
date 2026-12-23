#!/usr/bin/env bash
set -u

PROJECT_ROOT="/home/mrflow/Projects/FlowCode"
cd "$PROJECT_ROOT" || {
    printf 'Tidak bisa membuka folder proyek: %s\n' "$PROJECT_ROOT"
    read -r -p "Tekan Enter untuk menutup..."
    exit 1
}

printf 'Menjalankan uploader FlowCode...\n\n'
python3 "$PROJECT_ROOT/upload-github-api.py"
status=$?

printf '\n'
if (( status == 0 )); then
    printf 'Uploader selesai.\n'
else
    printf 'Uploader gagal (kode keluar %s). Pesan di atas menjelaskan penyebabnya.\n' "$status"
fi
read -r -p "Tekan Enter untuk menutup..."
exit "$status"
