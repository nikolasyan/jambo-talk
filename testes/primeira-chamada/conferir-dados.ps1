<#
Abre o app de teste direto, sem o "Abrir o teste.cmd" (com --parado: sem rede, sem som e fora da
vista), de uma pasta temporária. Falha se ele não guardar tudo na pasta "dados" ao lado dele.

  .\testes\primeira-chamada\conferir-dados.ps1 -App target\primeira-chamada\jambo-teste.exe
#>
param([Parameter(Mandatory)] [string] $App)
$ErrorActionPreference = "Stop"
# O de verdade abriria os dados de verdade.
$texto = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $App).Path))
if (-not $texto.Contains("-teste.")) { throw "este não é o app de teste: não vou abrir" }
$pasta = Join-Path ([IO.Path]::GetTempPath()) ("jambo-direto-" + [guid]::NewGuid().ToString("N"))
$dados = Join-Path $pasta "dados"
New-Item -ItemType Directory $pasta | Out-Null
$exe = Join-Path $pasta "jambo-teste.exe"
Copy-Item -LiteralPath $App $exe
Remove-Item Env:JAMBO_DATA_DIR -ErrorAction SilentlyContinue
$processo = Start-Process -FilePath $exe -ArgumentList "--parado" -WorkingDirectory $env:SystemRoot -PassThru
try {
  $registro = Join-Path $dados "logs\jambo-talk.*.log"
  $fim = (Get-Date).AddSeconds(30)
  do {
    if ((Get-Date) -gt $fim) { throw "o app não usou a pasta dados ao lado dele" }
    Start-Sleep -Milliseconds 200
    $linhas = Get-ChildItem $registro -ErrorAction SilentlyContinue | Get-Content -Encoding UTF8
  } while (-not ($linhas | Select-String -SimpleMatch "Jambo Talk pronto"))
  $abrindo = ($linhas | Select-String -SimpleMatch "Jambo Talk abrindo" | Select-Object -First 1).Line
  if (-not $abrindo.Contains($dados)) { throw "o registro fala de outra pasta: $abrindo" }
  "ok      aberto direto, usa a pasta ao lado: $abrindo"
} finally {
  Stop-Process -Id $processo.Id -ErrorAction SilentlyContinue
  $processo.WaitForExit(5000) | Out-Null
  Remove-Item -Recurse -Force -LiteralPath $pasta -ErrorAction SilentlyContinue
}
