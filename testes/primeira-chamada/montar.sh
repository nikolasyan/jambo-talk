#!/usr/bin/env bash
# Monta a pasta da primeira chamada: o app novo, que abre sem instalar e com dados só dele.
# Uso, na raiz do projeto: bash testes/primeira-chamada/montar.sh
# Com o app aberto a partir da pasta de sempre: SAIDA=target/outra-pasta bash testes/...
set -euo pipefail
cd "$(dirname "$0")/../.."
onde=testes/primeira-chamada
saida="${SAIDA:-target/primeira-chamada}"
# Sem depender de peças do Windows que nem todo PC tem.
export RUSTFLAGS="-C target-feature=+crt-static" CARGO_TARGET_DIR=target/chamada CARGO_INCREMENTAL=0
cargo build --offline --release -j "${TAREFAS:-3}" -p jambo-desktop
mkdir -p "$saida"
cp target/chamada/release/jambo-desktop.exe "$saida/jambo-teste.exe"
cp "$onde/abrir.cmd" "$saida/Abrir o teste.cmd"
cp "$onde/leia-me.txt" "$saida/Leia-me.txt"
if grep -qaiE 'VCRUNTIME140|MSVCP140' "$saida/jambo-teste.exe"; then
  echo "o app ainda depende do VCRUNTIME140.dll" >&2
  exit 1
fi
powershell -NoProfile -ExecutionPolicy Bypass -File testes/janela/conferir.ps1 -App "$saida/jambo-teste.exe"
ls -la "$saida"
