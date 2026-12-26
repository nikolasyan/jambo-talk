<#
Abre o app final com --parado (sem rede, sem som e fora da vista), mostra a janela longe da tela e
fotografa. Falha se ela não desenhar: os testes do cargo rodam em outra versão e não veem isto.

  .\testes\janela\conferir.ps1 -App target\primeira-chamada\jambo-teste.exe
#>
param([Parameter(Mandatory)] [string] $App, [string] $Foto = "")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Janela {
  public delegate bool Cada(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Cada c, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Lado r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [StructLayout(LayoutKind.Sequential)] public struct Lado { public int L, T, R, B; }
  // A maior janela do processo é a do app.
  public static IntPtr Maior(uint processo) {
    IntPtr melhor = IntPtr.Zero; long area = 0;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p); Lado r;
      if (p == processo && GetWindowRect(h, out r)) {
        long a = (long)(r.R - r.L) * (r.B - r.T);
        if (a > area) { area = a; melhor = h; }
      }
      return true;
    }, IntPtr.Zero);
    return melhor;
  }
}
"@
[void][Janela]::SetProcessDpiAwarenessContext([IntPtr](-4))
$dados = Join-Path ([IO.Path]::GetTempPath()) ("jambo-janela-" + [guid]::NewGuid().ToString("N"))
$env:JAMBO_DATA_DIR = $dados
$processo = Start-Process -FilePath (Resolve-Path -LiteralPath $App).Path -ArgumentList "--parado" -PassThru
try {
  $registro = Join-Path $dados "logs\*.log"
  $fim = (Get-Date).AddSeconds(20)
  while (-not (Get-ChildItem $registro -ErrorAction SilentlyContinue | Select-String -SimpleMatch "Jambo Talk pronto")) {
    if ((Get-Date) -gt $fim) { throw "o app não ficou pronto em 20 s" }
    Start-Sleep -Milliseconds 200
  }
  $janela = [Janela]::Maior($processo.Id)
  $lado = New-Object Janela+Lado
  [void][Janela]::GetWindowRect($janela, [ref] $lado)
  if ($lado.L -gt -4000) { throw "a janela não está fora da tela: não vou mostrar" }
  [void][Janela]::ShowWindow($janela, 4)
  # Some e volta, como pelo ícone perto do relógio.
  foreach ($vez in "ao abrir", "depois de esconder e mostrar") {
    Start-Sleep 2
    $retrato = New-Object Drawing.Bitmap ($lado.R - $lado.L), ($lado.B - $lado.T)
    $tela = [Drawing.Graphics]::FromImage($retrato)
    $dc = $tela.GetHdc(); [void][Janela]::PrintWindow($janela, $dc, 2); $tela.ReleaseHdc($dc)
    $cores = @{}
    for ($x = 20; $x -lt $retrato.Width - 20; $x += 7) {
      for ($y = 60; $y -lt $retrato.Height - 20; $y += 7) { $cores[$retrato.GetPixel($x, $y).ToArgb()] = 1 }
    }
    if ($Foto) { $retrato.Save([IO.Path]::GetFullPath((Join-Path (Get-Location).Path $Foto))) }
    # Lisa, de qualquer cor, é janela que não desenhou.
    if ($cores.Count -lt 8) { throw "a janela não desenhou $vez ($($cores.Count) cores)" }
    "ok      a janela desenha $vez ($($cores.Count) cores)"
    [void][Janela]::ShowWindow($janela, 0); Start-Sleep -Milliseconds 500; [void][Janela]::ShowWindow($janela, 4)
  }
} finally {
  Stop-Process -Id $processo.Id -ErrorAction SilentlyContinue
  $processo.WaitForExit(5000) | Out-Null
  Remove-Item -Recurse -Force -LiteralPath $dados -ErrorAction SilentlyContinue
}
