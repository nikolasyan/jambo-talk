<#
Monta o instalador com o NSIS, depois de conferir que o app abre em qualquer PC.
  instalador\montar.ps1 -App jambo-talk.exe -Versao 0.2.0 -Saida pasta
#>
param(
  [Parameter(Mandatory)] [string] $App,
  [Parameter(Mandatory)] [string] $Versao,
  [Parameter(Mandatory)] [string] $Saida,
  # Só pra testar num PC que já tem o app (`testar.ps1`).
  [string] $Nome = "Jambo Talk",
  [string] $Id = "com.nikolasyan.jambotalk"
)
$ErrorActionPreference = "Stop"

$App = (Resolve-Path $App).Path
New-Item -ItemType Directory -Force $Saida | Out-Null
$Saida = (Resolve-Path $Saida).Path

# Os nomes das DLLs ficam escritos no executável. Estas vêm num pacote da Microsoft que nem todo
# PC tem: sem elas o app nem abre, e sem dizer por quê. Falta o +crt-static na compilação.
$texto = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($App))
foreach ($dll in "VCRUNTIME140", "MSVCP140") {
  if ($texto.IndexOf($dll, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
    throw "O app pede $dll, que falta em alguns PCs."
  }
}
$dito = (Get-Item $App).VersionInfo.ProductVersion
if ($dito -ne $Versao) { throw "O app diz que é a versão '$dito', e não a $Versao." }

$makensis = Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $makensis) { $makensis = Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe" }
if (-not (Test-Path $makensis)) { throw "O NSIS não está neste PC." }

# Sem espaço no nome: o GitHub trocaria por ponto, e o endereço do aviso não bateria.
$instalador = Join-Path $Saida "$($Nome.Replace(' ', '.'))_${Versao}_x64-setup.exe"
& $makensis /INPUTCHARSET UTF8 /WX "/DVERSION=$Versao" "/DNAME=$Nome" "/DID=$Id" "/DAPP=$App" "/DOUT=$instalador" (Join-Path $PSScriptRoot "jambo-talk.nsi")
if ($LASTEXITCODE -ne 0) { throw "O NSIS não montou o instalador (código $LASTEXITCODE)." }
Write-Output $instalador
