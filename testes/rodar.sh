#!/usr/bin/env bash
# Os testes do app em Rust, sem tocar som nem abrir microfone, câmera ou captura.
#   bash testes/rodar.sh              o rápido, a cada mudança: estilo, avisos e quase todos os testes
#   bash testes/rodar.sh core         o rápido, só das partes ditas (core, media, video, app, ui, pc, desktop)
#   bash testes/rodar.sh --tudo       também as simulações de rede e de vídeo, que levam minutos. Antes de um
#                                     pacote ou quando a mudança é nelas, e com o PC sem mais nada pesado:
#                                     elas medem tempo, e um PC ocupado faz parecer defeito.
# Fica de fora `jambo-video/tests/janela.rs`, que captura uma janela de verdade na tela.
set -uo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/testes}"
tarefas="${TAREFAS:-5}"
tudo=
partes=()
for p in "$@"; do
  if [ "$p" = --tudo ]; then tudo=1; else partes+=("$p"); fi
done
[ ${#partes[@]} -gt 0 ] || partes=(core media video app ui pc desktop)
dos=()
for p in "${partes[@]}"; do dos+=(-p "jambo-$p"); done
tem() { [[ " ${partes[*]} " == *" $1 "* ]]; }

falhas=0
passo() {
  local nome="$1" antes=$SECONDS saida
  shift
  if saida=$(nice -n 15 "$@" 2>&1); then
    echo "ok     $nome ($((SECONDS - antes)) s)"
  else
    falhas=$((falhas + 1))
    echo "FALHOU $nome ($((SECONDS - antes)) s)"
    grep -E '^(error|warning)|-->|FAILED|panicked' -A3 <<<"$saida" | head -60
  fi
}
teste() { passo "$1" cargo test --offline -j "$tarefas" "${@:2}"; }

passo "estilo" cargo fmt --all --check
passo "avisos do compilador" cargo clippy --offline -j "$tarefas" "${dos[@]}" --all-targets -- -D warnings
resto=()
for p in "${partes[@]}"; do [ "$p" = core ] || [ "$p" = video ] || resto+=(-p "jambo-$p"); done
tem core && teste "núcleo" -p jambo-core -- --skip critic
tem video && teste "imagem" -p jambo-video --lib
[ ${#resto[@]} -gt 0 ] && teste "o resto" "${resto[@]}"
if [ -n "$tudo" ]; then
  tem core && teste "simulações de rede" -p jambo-core --lib critic
  tem video && teste "simulações de vídeo" -p jambo-video --test chamada --test compressao
fi
[ "$falhas" -eq 0 ] && echo "tudo passou em $SECONDS s" || echo "$falhas parte(s) com falha, em $SECONDS s"
exit "$falhas"
