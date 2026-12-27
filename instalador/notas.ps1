<#
Escreve a descrição de uma release: o que o CHANGELOG.md diz daquela versão e como instalar. Falha
se a versão não tiver nada escrito.
  instalador\notas.ps1 -Versao 0.2.6 -Saida notas.md
#>
param(
  [Parameter(Mandatory)] [string] $Versao,
  [Parameter(Mandatory)] [string] $Saida
)
$ErrorActionPreference = "Stop"

$linhas = [IO.File]::ReadAllLines((Join-Path $PSScriptRoot "../CHANGELOG.md"))
$titulo = "## [$Versao]"
$dentro = $false
$blocos = New-Object Collections.Generic.List[string]
$novo = $true
foreach ($linha in $linhas) {
  if ($linha.StartsWith("## ")) {
    if ($dentro) { break }
    $dentro = $linha.StartsWith($titulo)
    continue
  }
  if (-not $dentro) { continue }
  $texto = $linha.Trim()
  if ($texto -eq "") {
    if ($blocos.Count -gt 0 -and $blocos[$blocos.Count - 1] -ne "") { $blocos.Add("") }
    $novo = $true
  } elseif ($novo -or $texto.StartsWith("- ") -or $texto.StartsWith("#")) {
    $blocos.Add($linha.TrimEnd())
    $novo = $texto.StartsWith("#")
  } else {
    # O GitHub quebraria a linha onde o arquivo quebra.
    $blocos[$blocos.Count - 1] += " $texto"
  }
}
$novidades = ($blocos -join "`n").Trim()
if ($novidades -eq "") { throw "O CHANGELOG.md não diz nada da versão $Versao." }

$notas = @"
## Novidades

$novidades

## Como instalar

Baixe o instalador (.exe) aqui embaixo e rode no Windows. Quem já tem o app recebe esta versão sozinho.
"@
$destino = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Saida)
[IO.File]::WriteAllText($destino, $notas.Replace("`r`n", "`n"), (New-Object Text.UTF8Encoding $false))
Write-Output $destino
