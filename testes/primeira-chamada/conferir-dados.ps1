<#
Abre o app de teste direto, sem o "Abrir o teste.cmd" (com --parado: sem rede, sem som e fora da
vista), de duas pastas temporárias ao mesmo tempo. Falha se cada um não guardar tudo na pasta "dados"
ao lado dele, ou se um impedir o outro de abrir. Só fecha os que abriu: um app de teste que já esteja
aberto noutra pasta continua como está.

  .\testes\primeira-chamada\conferir-dados.ps1 -App target\primeira-chamada\jambo-teste.exe
#>
param([Parameter(Mandatory)] [string] $App)
$ErrorActionPreference = "Stop"
# O de verdade abriria os dados de verdade.
$texto = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $App).Path))
if (-not $texto.Contains("-teste.")) { throw "este não é o app de teste: não vou abrir" }
$raiz = Join-Path ([IO.Path]::GetTempPath()) ("jambo-direto-" + [guid]::NewGuid().ToString("N"))
Remove-Item Env:JAMBO_DATA_DIR -ErrorAction SilentlyContinue
$processos = @()
try {
  foreach ($nome in "um", "dois") {
    $pasta = Join-Path $raiz $nome
    $dados = Join-Path $pasta "dados"
    New-Item -ItemType Directory $pasta | Out-Null
    $exe = Join-Path $pasta "jambo-teste.exe"
    Copy-Item -LiteralPath $App $exe
    $processo = Start-Process -FilePath $exe -ArgumentList "--parado" -WorkingDirectory $env:SystemRoot -PassThru
    $processos += $processo
    $registro = Join-Path $dados "logs\jambo-talk.*.log"
    $fim = (Get-Date).AddSeconds(30)
    do {
      if ($processo.HasExited -and -not (Test-Path $registro)) {
        throw "o app ($nome) fechou sozinho antes de abrir: outro aberto segurou a trava dele?"
      }
      if ((Get-Date) -gt $fim) { throw "o app ($nome) não ficou pronto com a pasta dados ao lado dele" }
      Start-Sleep -Milliseconds 200
      $linhas = Get-ChildItem $registro -ErrorAction SilentlyContinue | Get-Content -Encoding UTF8
    } while (-not ($linhas | Select-String -SimpleMatch "Jambo Talk pronto"))
    $abrindo = ($linhas | Select-String -SimpleMatch "Jambo Talk abrindo" | Select-Object -First 1).Line
    if (-not $abrindo.Contains($dados)) { throw "o registro fala de outra pasta: $abrindo" }
    "ok      aberto direto, usa a pasta ao lado: $abrindo"
  }
  if ($processos[0].HasExited) { throw "abrir o segundo fechou o primeiro" }
  "ok      dois abertos ao mesmo tempo, cada um na sua pasta"
} finally {
  foreach ($processo in $processos) {
    if (-not $processo.HasExited) { Stop-Process -Id $processo.Id -ErrorAction SilentlyContinue }
    $processo.WaitForExit(5000) | Out-Null
  }
  Remove-Item -Recurse -Force -LiteralPath $raiz -ErrorAction SilentlyContinue
}
