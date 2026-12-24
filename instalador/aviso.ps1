<#
Escreve o latest.json, o aviso de versão nova que os apps procuram. Precisa do instalador e da
assinatura dele (.sig) lado a lado.
  instalador\aviso.ps1 -Instalador pasta\Jambo.Talk_0.2.0_x64-setup.exe -Versao 0.2.0 -Repositorio dono/nome
#>
param(
  [Parameter(Mandatory)] [string] $Instalador,
  [Parameter(Mandatory)] [string] $Versao,
  [Parameter(Mandatory)] [string] $Repositorio,
  [string] $Notas = ""
)
$ErrorActionPreference = "Stop"

$arquivo = Get-Item $Instalador
$assinatura = [IO.File]::ReadAllText("$($arquivo.FullName).sig").Trim()

# A v0.1.3 e as próximas recusam um instalador cuja assinatura não diga a versão.
$dentro = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($assinatura))
if ($dentro -notmatch "(?m)^trusted comment: .*\bversion:$([regex]::Escape($Versao))\s*$") {
  throw "A assinatura não diz que é da versão $Versao."
}

$pc = [ordered]@{
  signature = $assinatura
  url = "https://github.com/$Repositorio/releases/download/v$Versao/$($arquivo.Name)"
}
$aviso = [ordered]@{
  version = $Versao
  notes = $Notas
  pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = [ordered]@{ "windows-x86_64-nsis" = $pc; "windows-x86_64" = $pc }
}
$destino = Join-Path $arquivo.DirectoryName "latest.json"
# Sem a marca de UTF-8 no começo: ela estragaria o JSON pra quem lê.
[IO.File]::WriteAllText($destino, ($aviso | ConvertTo-Json -Depth 4), (New-Object Text.UTF8Encoding $false))
Write-Output $destino
