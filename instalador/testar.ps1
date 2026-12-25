<#
Instala, atualiza com o app aberto e desinstala, conferindo cada passo. Tudo em silêncio.

No GitHub, com os nomes de verdade e passando por cima da versão publicada:
  instalador\testar.ps1 -Novo novo.exe -Versao 0.2.0 -Antigo v0.1.3.exe
Num PC de verdade, só com um instalador montado com outro nome e outro ID (`montar.ps1 -Nome -Id`):
  instalador\testar.ps1 -Novo teste.exe -Versao 0.2.0 -Nome "Jambo Teste" -Id com.nikolasyan.jambotalk.teste -Pronto "Jambo Talk pronto"
#>
param(
  [Parameter(Mandatory)] [string] $Novo,
  [Parameter(Mandatory)] [string] $Versao,
  [string] $Antigo = "",
  # Só o app de verdade escreve isto no registro: um programa vazio não.
  [string] $Pronto = "",
  [string] $Nome = "Jambo Talk",
  [string] $Id = "com.nikolasyan.jambotalk"
)
$ErrorActionPreference = "Stop"

$chave = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$Nome"
$pasta = Join-Path $env:LOCALAPPDATA $Nome
$app = Join-Path $pasta "jambo-talk.exe"
$dados = Join-Path $env:APPDATA $Id
$inicio = Join-Path ([Environment]::GetFolderPath("Programs")) "$Nome.lnk"
$mesa = Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "$Nome.lnk"

# O teste apaga o app e os dados no fim: nunca em cima do que alguém usa.
if ((Test-Path $chave) -or (Test-Path $pasta) -or (Test-Path $dados)) {
  throw "O $Nome já está neste PC. O teste apagaria os dados dele, e por isso não começou."
}

# O nome do instalador é de teste, mas o app dentro dele é o de verdade, e abriria os dados de
# verdade deste PC. O instalador passa isto pro app que ele abre.
$antes_dir = $env:JAMBO_DATA_DIR
# Parado, ele não usa a rede, e o Windows não pergunta do firewall.
$jeito = ""
if ($Id -ne "com.nikolasyan.jambotalk") { $env:JAMBO_DATA_DIR = $dados; $jeito = "--parado" }

function Conferir([bool] $certo, [string] $o_que) {
  if (-not $certo) { throw "FALHOU: $o_que" }
  Write-Output "ok  $o_que"
}

function Rodar([string] $programa, [string] $argumentos, [int] $segundos = 60) {
  $p = Start-Process -FilePath $programa -ArgumentList $argumentos -PassThru
  $null = $p.Handle # sem isto o código de saída vem vazio
  if (-not $p.WaitForExit($segundos * 1000)) { $p.Kill(); throw "FALHOU: $programa $argumentos não terminou" }
  $p.ExitCode
}

function Aberto { @(Get-Process -Name "jambo-talk" -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }) }

function Esperar([scriptblock] $o_que, [int] $segundos = 20) {
  $fim = (Get-Date).AddSeconds($segundos)
  while ((Get-Date) -lt $fim) { if (& $o_que) { return $true }; Start-Sleep -Milliseconds 250 }
  $false
}

function Tirar([string] $extra) {
  # O desinstalador se copia pra outra pasta e volta na hora; com _?= ele termina de verdade.
  $codigo = Rodar "$pasta\uninstall.exe" "/S $extra _?=$pasta"
  Remove-Item "$pasta\uninstall.exe" -ErrorAction SilentlyContinue
  Remove-Item $pasta -ErrorAction SilentlyContinue
  $codigo
}

try {
  if ($Antigo) {
    Conferir ((Rodar $Antigo "/S") -eq 0) "a versão antiga instala"
  } else {
    Conferir ((Rodar $Novo "/S") -eq 0) "instala do zero"
  }
  Conferir (Test-Path $app) "o app está na pasta"
  Conferir ((Test-Path $inicio) -and (Test-Path $mesa)) "os atalhos existem"

  New-Item -ItemType Directory -Force $dados | Out-Null
  Set-Content (Join-Path $dados "teste.txt") "meu"
  # Quem apagou o atalho da mesa não quer ele de volta a cada atualização.
  Remove-Item $mesa

  $p = if ($jeito) { Start-Process -FilePath $app -ArgumentList $jeito -PassThru } else { Start-Process -FilePath $app -PassThru }
  Conferir (Esperar { (Aberto).Count -gt 0 }) "o app abre"
  Conferir ((Rodar $Novo "/P /UPDATE /R /ARGS $jeito" 90) -eq 0) "atualiza com o app aberto"
  Conferir ($p.HasExited) "o app de antes fechou"
  Conferir (Esperar { (Aberto).Count -gt 0 }) "a versão nova abriu sozinha"
  Start-Sleep -Seconds 5
  Conferir ((Aberto).Count -gt 0) "e continua aberta"
  if ($Pronto) {
    # Um app que só mostrou uma caixa de erro também continuaria aberto.
    $registro = { Select-String -Path (Join-Path $dados "logs\*.log") -SimpleMatch $Pronto -ErrorAction SilentlyContinue }
    Conferir ([bool](Esperar $registro 30)) "a janela apareceu, e o app está de pé"
  }

  $info = Get-ItemProperty $chave
  Conferir ($info.DisplayVersion -eq $Versao) "o Windows mostra a versão $Versao"
  Conferir ($info.UninstallString -eq "`"$pasta\uninstall.exe`"") "e sabe desinstalar"
  Conferir (-not (Test-Path $mesa)) "o atalho apagado não voltou"
  Conferir (Test-Path $inicio) "o do menu Iniciar ficou"
  Conferir (@(Get-ChildItem $pasta | Where-Object { $_.Name -notin "jambo-talk.exe", "uninstall.exe" }).Count -eq 0) "não sobrou arquivo da troca"
  Conferir (Test-Path (Join-Path $dados "teste.txt")) "os dados ficaram"

  # Uma pasta no lugar do arquivo novo: tem que falhar sem estragar o que já estava lá.
  (Aberto) | Stop-Process -Force
  Conferir (Esperar { (Aberto).Count -eq 0 }) "o app fechou"
  Start-Sleep -Milliseconds 500
  $antes = (Get-FileHash $app).Hash
  New-Item -ItemType Directory "$app.new" | Out-Null
  $codigo = Rodar $Novo "/S" 90
  Remove-Item "$app.new"
  Conferir ($codigo -ne 0) "sem conseguir gravar, dá erro, e não um falso certo"
  Conferir ((Get-FileHash $app).Hash -eq $antes) "e a versão de antes continua inteira"

  Conferir ((Tirar "") -eq 0) "desinstala"
  Conferir (-not (Test-Path $app) -and -not (Test-Path $chave) -and -not (Test-Path $inicio)) "o app e o atalho saíram"
  Conferir (Test-Path (Join-Path $dados "teste.txt")) "os dados ficam, se ninguém pediu pra apagar"

  Conferir ((Rodar $Novo "/S /NS") -eq 0) "instala de novo"
  Conferir (-not (Test-Path $inicio) -and -not (Test-Path $mesa)) "com /NS, sem atalhos"
  Conferir ((Tirar "/DELETEAPPDATA") -eq 0) "desinstala apagando os dados"
  Conferir (-not (Test-Path $dados)) "os dados saíram"
  Write-Output "Tudo certo."
} finally {
  $env:JAMBO_DATA_DIR = $antes_dir
  # Só o que este teste criou.
  (Aberto) | Stop-Process -Force -ErrorAction SilentlyContinue
  if (Test-Path "$pasta\uninstall.exe") { Start-Sleep 1; $null = Tirar "/DELETEAPPDATA" }
}
