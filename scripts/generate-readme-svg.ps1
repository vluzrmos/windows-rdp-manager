<#
.SYNOPSIS
  Gera docs/screenshots/dashboard.svg, a imagem de apresentação do README.
.DESCRIPTION
  Desenha a tela principal em vetor, com dados fictícios. O texto vira curva (WPF, mesma fonte
  do app), então a imagem fica igual em qualquer sistema e nítida em qualquer tamanho.
  Os ícones vêm da crate gpui-kit-assets, a mesma usada pelo app.

  É um desenho, não uma captura: se a interface mudar, rode scripts/generate-screenshots.ps1,
  compare com a captura real e ajuste as medidas aqui. Requer PowerShell 7 no Windows.
.EXAMPLE
  pwsh scripts/generate-readme-svg.ps1
#>
param([string]$Output = (Join-Path $PSScriptRoot '..\docs\screenshots\dashboard.svg'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore, WindowsBase, System.Drawing.Common

$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$inv = [Globalization.CultureInfo]::InvariantCulture
$W = 1120; $H = 672

# Cores de src/ui/theme.rs
$shell = '#0b0f19'; $sidebar = '#0d1322'; $main = '#0e1424'; $titlebar = '#0f172a'; $cardBg = '#131b2e'
$s950 = '#020617'; $s900 = '#0f172a'; $s800 = '#1e293b'; $s700 = '#334155'
$s500 = '#64748b'; $s400 = '#94a3b8'; $s300 = '#cbd5e1'; $s200 = '#e2e8f0'; $white = '#ffffff'
$blue600 = '#2563eb'; $blue500 = '#3b82f6'; $blue400 = '#60a5fa'; $blue300 = '#93c5fd'
$blue900 = '#1e3a8a'; $blue950 = '#172554'
$green = '#34d399'; $rose = '#fb7185'; $amber = '#fbbf24'; $cyan = '#22d3ee'

$svg = [Text.StringBuilder]::new()
function Add($s) { [void]$svg.Append($s).Append("`n") }
function N($v) { ([Math]::Round([double]$v, 2)).ToString($inv) }

function Rect($x, $y, $w, $h, $r, $fill, $fillOp = 1, $stroke = $null, $strokeOp = 1) {
    # A borda do app fica dentro da caixa.
    $i = $stroke ? 0.5 : 0
    $a = "<rect x=`"$(N ($x + $i))`" y=`"$(N ($y + $i))`" width=`"$(N ($w - 2 * $i))`" height=`"$(N ($h - 2 * $i))`" rx=`"$(N ([Math]::Max(0, $r - $i)))`" fill=`"$fill`""
    if ($fillOp -ne 1) { $a += " fill-opacity=`"$(N $fillOp)`"" }
    if ($stroke) { $a += " stroke=`"$stroke`"" }
    if ($stroke -and $strokeOp -ne 1) { $a += " stroke-opacity=`"$(N $strokeOp)`"" }
    Add "$a/>"
}
function Dot($cx, $cy, $r, $fill) { Add "<circle cx=`"$(N $cx)`" cy=`"$(N $cy)`" r=`"$r`" fill=`"$fill`"/>" }

$faces = @{}
foreach ($weight in 'Normal', 'SemiBold', 'Bold') {
    $faces[$weight] = [Windows.Media.Typeface]::new(
        [Windows.Media.FontFamily]::new('Segoe UI'), [Windows.FontStyles]::Normal,
        [Windows.FontWeights]::$weight, [Windows.FontStretches]::Normal)
}
function Format($text, $size, $weight) {
    [Windows.Media.FormattedText]::new($text, $inv, 'LeftToRight', $faces[$weight], $size,
        [Windows.Media.Brushes]::Black, $null, 'Ideal', 1)
}
function Measure-Label($text, $size, $weight = 'SemiBold') {
    (Format $text $size $weight).WidthIncludingTrailingWhitespace
}
# $cy é o centro da linha, como no layout do app. Âncora: start, middle ou end.
function Label($text, $x, $cy, $size, $fill, $weight = 'Normal', $anchor = 'start') {
    $ft = Format $text $size $weight
    $tw = $ft.WidthIncludingTrailingWhitespace
    if ($anchor -eq 'middle') { $x -= $tw / 2 } elseif ($anchor -eq 'end') { $x -= $tw }
    # O DirectWrite do app arredonda a linha de base para cima nos tamanhos maiores.
    $lift = $size -ge 14 ? 0.9 : ($size -ge 11 ? 0.5 : 0)
    $baseline = $cy - $ft.Height / 2 - $lift + $ft.Baseline
    $uses = [Text.StringBuilder]::new()
    for ($k = 0; $k -lt $text.Length; $k++) {
        $char = $text[$k]
        if ($char -eq ' ') { continue }
        # Posição pela largura do prefixo, para manter o espaçamento entre pares de letras.
        $gx = (Measure-Label $text.Substring(0, $k + 1) $em $weight) - (Measure-Label "$char" $em $weight)
        [void]$uses.Append("<use href=`"#$(Get-Glyph $char $weight)`" x=`"$([Math]::Round($gx).ToString($inv))`"/>")
    }
    Add "<g transform=`"translate($(N $x) $(N $baseline)) scale($(($size / $em).ToString('0.####', $inv)))`" fill=`"$fill`">$uses</g>"
}

# Cada letra é gravada uma única vez em <defs>, em um quadrado de $em unidades, e reutilizada.
$em = 1000
$glyphs = [Collections.Generic.Dictionary[string, object]]::new([StringComparer]::Ordinal)
function Get-Glyph($char, $weight) {
    $key = "$weight$char"
    if (-not $glyphs.ContainsKey($key)) {
        $ft = Format "$char" $em $weight
        $geometry = $ft.BuildGeometry([Windows.Point]::new(0, -$ft.Baseline))
        $path = [Windows.Media.PathGeometry]::CreateFromGeometry($geometry).ToString($inv) -replace '^F1', ''
        $path = [regex]::Replace($path, '-?\d+(\.\d+)?(E-?\d+)?', {
            param($m) [Math]::Round([double]::Parse($m.Value, $inv)).ToString($inv)
        })
        $glyphs[$key] = @{ id = "g$($glyphs.Count)"; path = $path }
    }
    $glyphs[$key].id
}

$metadata = cargo metadata --format-version 1 --locked --manifest-path (Join-Path $root 'Cargo.toml') | ConvertFrom-Json -AsHashtable
$assets = ($metadata.packages | Where-Object { $_.name -eq 'gpui-kit-assets' } | Select-Object -First 1).manifest_path
$iconDir = Join-Path (Split-Path $assets) 'assets\icons'
function Icon($name, $cx, $cy, $size, $color) {
    $raw = Get-Content (Join-Path $iconDir "$name.svg") -Raw
    $inner = [regex]::Match($raw, '(?s)<svg[^>]*>(.*)</svg>').Groups[1].Value -replace '\s+', ' '
    Add "<g transform=`"translate($(N ($cx - $size / 2)) $(N ($cy - $size / 2))) scale($(($size / 24).ToString('0.####', $inv)))`" fill=`"none`" stroke=`"$color`" stroke-width=`"2`" stroke-linecap=`"round`" stroke-linejoin=`"round`">$($inner.Trim())</g>"
}

function Get-LogoBase64 {
    $source = [Drawing.Image]::FromFile((Join-Path $root 'assets\icon.png'))
    $bitmap = [Drawing.Bitmap]::new(80, 80)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.InterpolationMode = 'HighQualityBicubic'
    $g.PixelOffsetMode = 'HighQuality'
    $g.DrawImage($source, 0, 0, 80, 80)
    $stream = [IO.MemoryStream]::new()
    $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bitmap.Dispose(); $source.Dispose()
    [Convert]::ToBase64String($stream.ToArray())
}

# Mesmas conexões fictícias de examples/screenshot.rs
$cards = @(
    @{ name = 'INFRA-DC01-AD'; group = 'Infraestrutura'; host = '192.168.10.10'; user = 'CORP\admin_infra'; badges = @('admin'); tag = '#ad'; fav = $true; last = '21/09 11:13'; ping = '4ms' }
    @{ name = 'PRD-APP-SERVER-01'; group = 'Produção'; host = '10.0.1.15'; user = 'CORP\administrator'; badges = @('multimon', 'drives'); tag = '#web'; fav = $true; last = '21/09 13:13'; ping = '9ms' }
    @{ name = 'PRD-SQL-NODE1'; group = 'Produção'; host = '10.0.1.40'; user = 'CORP\dba_admin'; badges = @('admin'); tag = '#ad'; fav = $true; last = '20/09 15:46'; ping = '6ms' }
    @{ name = 'DEV-BUILD-WIN11'; group = 'Desenvolvimento'; host = '192.168.30.50'; user = 'developer'; badges = @('multimon', 'drives'); tag = '#web'; fav = $false; last = '21/09 08:26'; ping = '15ms' }
    @{ name = 'HML-ERP-01'; group = 'Homologação'; host = '172.16.2.100'; user = 'erp_operador'; badges = @('drives'); tag = '#web'; fav = $false; last = '20/09 13:00'; ping = '24ms' }
    @{ name = 'HML-QA-WORKBENCH'; group = 'Homologação'; host = '172.16.2.110'; user = 'tester01'; badges = @(); tag = $null; fav = $false; last = $null; ping = $null }
)

Add "<svg xmlns=`"http://www.w3.org/2000/svg`" width=`"$W`" height=`"$H`" viewBox=`"0 0 $W $H`" role=`"img`" aria-labelledby=`"t`">"
Add '<title id="t">Tela principal do Windows RDP Manager com conexões de exemplo</title>'
Add "<defs><clipPath id=`"win`"><rect width=`"$W`" height=`"$H`" rx=`"10`"/></clipPath><clipPath id=`"logo`"><rect x=`"12`" y=`"9.5`" width=`"20`" height=`"20`" rx=`"4`"/></clipPath></defs>"
Add '<g clip-path="url(#win)">'
Rect 0 0 $W $H 0 $main

# Barra de título
Rect 0 0 $W 39 0 $titlebar
Rect 0 39 $W 1 0 $s800
Add "<image x=`"12`" y=`"9.5`" width=`"20`" height=`"20`" clip-path=`"url(#logo)`" href=`"data:image/png;base64,$(Get-LogoBase64)`"/>"
Label 'Windows RDP Manager' 42 19.5 12 $s200 'SemiBold'
Rect 181 8.5 107 22 4 $blue950 0.65 $blue900 0.5
Icon 'shield-check' 194 19.5 12 $blue400
Label 'DPAPI Protegido' 204 19.5 10 $blue400 'SemiBold'
Icon 'minus' ($W - 90) 19.5 14 $s400
Icon 'square' ($W - 54) 19.5 12 $s400
Icon 'x' ($W - 18) 19.5 15 $s400

# Barra lateral
Rect 0 40 255 ($H - 40) 0 $sidebar
Rect 255 40 1 ($H - 40) 0 $s800 0.85
$online = @($cards | Where-Object { $_.ping }).Count
$i = 0
foreach ($box in @(@('Online', $online, $green), @('Offline', ($cards.Count - $online), $rose))) {
    $x = 12 + 119.5 * $i++
    Rect $x 52 111.5 64.5 8 $s900 0.65 $s800 0.65
    Label $box[0] ($x + 11) 72.5 11 $s400 'SemiBold'
    Label "$($box[1])" ($x + 11) 95 14 $box[2] 'Bold'
}
Rect 12 132.5 231 36 8 $blue600
Icon 'server' 31.5 150.5 15 $white
Label 'Todas as Conexões' 49 150.5 12 $white 'SemiBold'
Rect 212 140.5 19 20 9.5 $blue500 0.5
Label "$($cards.Count)" 221.5 150.5 11 $white 'SemiBold' 'middle'
Icon 'star' 31.5 190.5 15 $amber
Label 'Favoritos' 49 190.5 12 $s300 'SemiBold'
Rect 212 180.5 19 20 9.5 $s800
Label "$(@($cards | Where-Object { $_.fav }).Count)" 221.5 190.5 11 $s400 'SemiBold' 'middle'
Label 'GRUPOS' 20 235.5 11 $s400 'SemiBold'
Icon 'plus' 224 235.5 14 $s400
$y = 268.5
foreach ($group in ($cards | Group-Object { $_.group } | Sort-Object Name)) {
    Icon 'folder' 31 $y 14 $s500
    Label $group.Name 46 $y 12 $s400
    Label "$($group.Count)" 231 $y 10 $s500 'Normal' 'end'
    $y += 33.5
}
Rect 0 ($H - 139) 255 139 0 $s950 0.4
Rect 0 ($H - 139) 255 1 0 $s800 0.85
$i = 0
foreach ($item in @(@('cloud-download', 'Backup & Exportar'), @('settings', 'Configurações'), @('info', 'Sobre'))) {
    $y = $H - 109 + 39.5 * $i++
    Icon $item[0] 31.5 $y 15 $s400
    Label $item[1] 49 $y 12 $s300
}

# Cabeçalho
Rect 256 40 ($W - 256) 63 0 $titlebar 0.55
Rect 256 103 ($W - 256) 1 0 $s800 0.85
Rect 280 50.5 408 42 8 $s900 0.9 $s700 0.65
Icon 'search' 298.5 71.5 15 $s400
Label 'Buscar por nome, host, usuário ou grupo...' 324 72 14 $s400
Rect 638 60.5 39 22 4 $s800 1 $s700
Label 'Ctrl K' 657.5 71.5 10 $s400 'Normal' 'middle'
Rect 704.5 60 37 23 11.5 $s900 1 $s800
Label '#ad' 723 71.5 11 $s400 'SemiBold' 'middle'
Rect 747.5 60 46 23 11.5 $s900 1 $s800
Label '#web' 770.5 71.5 11 $s400 'SemiBold' 'middle'
Rect 809 55 33 33 8 $s900 1 $s800
Icon 'refresh-cw' 825.5 71.5 15 $s300
Rect 852 55 33 33 8 $s900 1 $s800
Icon 'panel-top' 868.5 71.5 15 $s300
Rect 895 55 60 33 8 $s900 1 $s800
Rect 898 58 27 27 6 $s800
Icon 'layout-grid' 911.5 71.5 15 $blue400
Icon 'list' 938.5 71.5 15 $s400
Rect 965 54.5 131 33.5 8 $blue600
Icon 'plus' 986.5 71.5 15 $white
Label 'Nova Conexão' 1002 71.5 12 $white 'SemiBold'

# Cards
$cw = 784 / 3
for ($n = 0; $n -lt $cards.Count; $n++) {
    $c = $cards[$n]
    $x = 280 + ($n % 3) * ($cw + 16)
    $y = 128 + [Math]::Floor($n / 3) * 265.5
    $in = $x + 17
    $right = $x + $cw
    # A fila é 2 px mais alta quando tem o selo Admin, que possui borda.
    $rowStart = [Math]::Floor($n / 3) * 3
    $extra = ($cards[$rowStart..($rowStart + 2)].badges -contains 'admin') ? 2 : 0
    $foot = $y + 190 + $extra
    Rect $x $y $cw (247.5 + $extra) 12 $cardBg 0.92 $s800 0.85

    $w1 = (Measure-Label $c.group 10) + 18
    Rect $in ($y + 17.5) $w1 22 4 $s800 1 $s700
    Label $c.group ($in + 9) ($y + 28.5) 10 $s300 'SemiBold'
    $status = $c.ping ?? 'Offline'
    $tone = $c.ping ? @('#022c22', '#065f46', $green) : @('#4c0519', '#9f1239', $rose)
    $px = $in + $w1 + 6
    Rect $px ($y + 17.5) ((Measure-Label $status 10) + 24) 22 4 $tone[0] 0.7 $tone[1] 0.45
    Dot ($px + 10) ($y + 28.5) 3 ($c.ping ? $green : '#f43f5e')
    Label $status ($px + 17) ($y + 28.5) 10 $tone[2] 'SemiBold'
    Icon 'star' ($right - 55.5) ($y + 28.5) 15 ($c.fav ? $amber : $s500)
    Icon 'ellipsis-vertical' ($right - 28.5) ($y + 28.5) 15 $s400

    Label $c.name $in ($y + 64) 14 $white 'SemiBold'
    Label $c.host $in ($y + 87) 12 $s400
    Label $c.user $in ($y + 107.5) 11 $s400

    $bx = $in
    $tagY = $y + 156
    foreach ($badge in $c.badges) {
        switch ($badge) {
            'admin' {
                Rect $bx ($y + 128) 59 22 4 '#451a03' 0.8 '#92400e' 0.45
                Icon 'shield' ($bx + 12.5) ($y + 139) 11 $amber
                Label 'Admin' ($bx + 22) ($y + 139) 10 $amber
                $tagY += 2
            }
            'multimon' {
                Rect $bx ($y + 128) 75 20 4 $s800 0.8
                Icon 'monitor' ($bx + 11.5) ($y + 138) 11 $blue400
                Label 'Multi-mon' ($bx + 21) ($y + 138) 10 $s300
                $bx += 79
            }
            'drives' {
                Rect $bx ($y + 128) 55 20 4 $s800 0.8
                Icon 'hard-drive' ($bx + 11.5) ($y + 138) 11 $cyan
                Label 'Drives' ($bx + 21) ($y + 138) 10 $s300
            }
        }
    }
    if ($c.tag) {
        Rect $in $tagY ((Measure-Label $c.tag 10) + 16) 22 11 $blue950 0.7 $blue900 0.75
        Label $c.tag ($in + 8) ($tagY + 11) 10 $blue300 'SemiBold'
    }

    Rect $in $foot ($cw - 34) 1 0 $s800 0.65
    if ($c.last) {
        Icon 'clock' ($in + 5.5) ($foot + 24.5) 11 $s500
        Label $c.last ($in + 15) ($foot + 24.5) 10 $s500
    } else {
        Label 'Nunca conectado' $in ($foot + 24.5) 10 $s500
    }
    Rect ($right - 107) ($foot + 9) 90 31.5 8 $blue600
    Icon 'play' ($right - 89.5) ($foot + 24.5) 12 $white
    Label 'Conectar' ($right - 78) ($foot + 25) 12 $white 'SemiBold'
}
Add '</g>'
Add "<rect x=`"0.5`" y=`"0.5`" width=`"$($W - 1)`" height=`"$($H - 1)`" rx=`"9.5`" fill=`"none`" stroke=`"$s700`"/>"
Add '</svg>'
$defs = -join ($glyphs.Values | ForEach-Object { "<path id=`"$($_.id)`" d=`"$($_.path)`"/>" })
[void]$svg.Replace('</defs>', "$defs</defs>")

$Output = [IO.Path]::GetFullPath($Output)
[IO.File]::WriteAllText($Output, $svg.ToString(), [Text.UTF8Encoding]::new($false))
"SVG salvo: $Output ($([Math]::Round((Get-Item $Output).Length / 1KB)) KB)"
