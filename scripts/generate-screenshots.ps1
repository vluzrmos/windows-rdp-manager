<#
.SYNOPSIS
  Captura uma tela do app em alta resolução, para conferir a interface e a imagem do README.
.DESCRIPTION
  Compila e abre examples/screenshot.rs (app real, com dados fictícios em pasta temporária),
  renderiza a janela na escala pedida, mesmo em monitor comum, e salva só a área do app.
  Não usa os dados nem a instância do aplicativo instalado. Requer PowerShell 7 (pwsh).
.EXAMPLE
  pwsh scripts/generate-screenshots.ps1
.EXAMPLE
  pwsh scripts/generate-screenshots.ps1 -Screen settings -Theme light
#>
param(
    [ValidateSet('grid', 'list', 'inactive', 'inactive-list', 'menu', 'edit', 'edit-display', 'edit-resources', 'edit-advanced', 'settings',
        'backup', 'about', 'password', 'delete', 'update', 'session', 'session-ended', 'session-fullscreen', 'certificate', 'certificate-changed')]
    [string]$Screen = 'grid',
    [ValidateSet('dark', 'light')][string]$Theme = 'dark',
    [int]$Width = 1120,
    [int]$Height = 680,
    [ValidateRange(1, 4)][int]$Scale = 2,
    [string]$Output = (Join-Path $PSScriptRoot "..\target\screenshots\$Screen-$Theme.png")
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Output = [IO.Path]::GetFullPath($Output)
[void](New-Item -ItemType Directory -Force (Split-Path $Output))

Add-Type -AssemblyName System.Drawing.Common
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Shot {
    public struct RECT { public int L, T, R, B; }
    public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr v);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hgt, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, ref RECT l);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
}
'@
[void][Shot]::SetThreadDpiAwarenessContext([IntPtr]-4) # Per-Monitor V2: coordenadas em pixels reais

Push-Location $root
try {
    cargo build --example screenshot
    if ($LASTEXITCODE -ne 0) { throw 'Falha ao compilar o exemplo.' }
} finally { Pop-Location }

$targetDir = $env:CARGO_TARGET_DIR ? $env:CARGO_TARGET_DIR : (Join-Path $root 'target')
$process = Start-Process (Join-Path $targetDir 'debug\examples\screenshot.exe') -ArgumentList $Screen, $Theme -PassThru -WindowStyle Hidden
try {
    $hwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 75 -and $hwnd -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 200
        if ($process.HasExited) { throw 'O exemplo encerrou antes de abrir a janela.' }
        $hwnd = [Shot]::FindWindow([NullString]::Value, "rdp-manager-screenshot-$Screen-$Theme")
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Janela não encontrada.' }
    Start-Sleep -Milliseconds 800

    $win = New-Object Shot+RECT
    $client = New-Object Shot+RECT
    $w = $Width * $Scale
    $h = $Height * $Scale

    # WM_DPICHANGED faz o app renderizar texto e ícones na escala pedida, sem ampliar a imagem.
    $dpi = 96 * $Scale
    [void][Shot]::GetWindowRect($hwnd, [ref]$win)
    [void][Shot]::SendMessage($hwnd, 0x02E0, [IntPtr](($dpi -shl 16) -bor $dpi), [ref]$win)

    # NOACTIVATE | NOSENDCHANGING, atrás das outras janelas: não rouba o foco e permite tamanho
    # maior que o monitor. Duas passadas para compensar as bordas invisíveis da janela.
    $outerW = $w; $outerH = $h
    for ($i = 0; $i -lt 2; $i++) {
        [void][Shot]::SetWindowPos($hwnd, [IntPtr]1, 0, 0, $outerW, $outerH, 0x0410)
        Start-Sleep -Milliseconds 300
        [void][Shot]::GetClientRect($hwnd, [ref]$client)
        $outerW += $w - $client.R
        $outerH += $h - $client.B
    }
    Start-Sleep -Milliseconds 1200
    [void][Shot]::GetClientRect($hwnd, [ref]$client)
    if ($client.R -ne $w -or $client.B -ne $h) {
        throw "Área do app ficou com $($client.R)x$($client.B); esperado ${w}x${h}."
    }

    # Leva o mouse virtual a uma área vazia, para nenhum item sair realçado (WM_MOUSEMOVE).
    [void][Shot]::PostMessage($hwnd, 0x0200, [IntPtr]0, [IntPtr]((($h - 8) -shl 16) -bor ($w - 8)))
    Start-Sleep -Milliseconds 300

    [void][Shot]::GetWindowRect($hwnd, [ref]$win)
    $origin = New-Object Shot+POINT
    [void][Shot]::ClientToScreen($hwnd, [ref]$origin)

    $full = [Drawing.Bitmap]::new($win.R - $win.L, $win.B - $win.T)
    $graphics = [Drawing.Graphics]::FromImage($full)
    $dc = $graphics.GetHdc()
    $ok = [Shot]::PrintWindow($hwnd, $dc, 2) # PW_RENDERFULLCONTENT (inclui DirectX)
    $graphics.ReleaseHdc($dc)
    if (-not $ok) { throw 'PrintWindow falhou.' }

    $crop = [Drawing.Rectangle]::new($origin.X - $win.L, $origin.Y - $win.T, $w, $h)
    $image = $full.Clone($crop, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $image.Save($Output, [Drawing.Imaging.ImageFormat]::Png)
    $image.Dispose(); $graphics.Dispose(); $full.Dispose()
    "Imagem salva: $Output (${w}x${h})"
} finally {
    if (-not $process.HasExited) { $process.Kill() }
}
