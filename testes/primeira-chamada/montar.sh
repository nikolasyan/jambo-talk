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
# O nome desta versão. Com ele gravado no programa, o app de teste guarda tudo na pasta "dados", ao
# lado dele, mesmo aberto direto, e não se atualiza sozinho (`crates/jambo-desktop/src/outside.rs`).
commit=$(git rev-parse --short HEAD)
git diff --quiet HEAD -- crates Cargo.toml Cargo.lock || commit="$commit-mexido"
export JAMBO_TESTE="0.2.0-teste.$(date +%Y%m%d).$commit"
cargo build --offline --release -j "${TAREFAS:-3}" -p jambo-desktop
mkdir -p "$saida"
cp target/chamada/release/jambo-desktop.exe "$saida/jambo-teste.exe"
cp "$onde/abrir.cmd" "$saida/Abrir o teste.cmd"
cp "$onde/leia-me.txt" "$saida/Leia-me.txt"
if ! grep -qaF "$JAMBO_TESTE" "$saida/jambo-teste.exe"; then
  echo "o app não saiu como versão de teste: aberto direto, usaria os dados de verdade" >&2
  exit 1
fi
if grep -qaiE 'VCRUNTIME140|MSVCP140' "$saida/jambo-teste.exe"; then
  echo "o app ainda depende do VCRUNTIME140.dll" >&2
  exit 1
fi
powershell -NoProfile -ExecutionPolicy Bypass -File testes/janela/conferir.ps1 -App "$saida/jambo-teste.exe"
powershell -NoProfile -ExecutionPolicy Bypass -File "$onde/conferir-dados.ps1" -App "$saida/jambo-teste.exe"
echo "versão $JAMBO_TESTE"
ls -la "$saida"
