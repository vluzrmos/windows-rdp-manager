<#
.SYNOPSIS
  Gera docs/screenshots/dashboard-dark.svg e dashboard-light.svg, as imagens do README.
.DESCRIPTION
  Desenha a tela principal em vetor, com dados fictícios. O texto e os ícones viram curvas (WPF,
  mesmas fontes do app), então a imagem fica igual em qualquer sistema e nítida em qualquer tamanho.

  É um desenho, não uma captura: se a interface mudar, rode scripts/generate-screenshots.ps1,
  compare com a captura real e ajuste as medidas aqui. Requer PowerShell 7 no Windows 11.
.EXAMPLE
  pwsh scripts/generate-readme-svg.ps1
#>
param([string]$OutputDirectory = (Join-Path $PSScriptRoot '..\docs\screenshots'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore, WindowsBase

$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$inv = [Globalization.CultureInfo]::InvariantCulture
$W = 1120; $H = 622

# Cores de src/ui/theme.rs, como cor ou cor@opacidade
$themes = [ordered]@{
    dark  = @{
        bg = '#202020'; text = '#ffffff'; muted = '#ffffff@0.7'; card = '#2d2d2d'; stroke = '#ffffff@0.09'
        control = '#ffffff@0.07'; hover = '#ffffff@0.11'; key = '#3b3b3b'; keyEdge = '#555555'
        accent = '#4cc2ff'; onAccent = '#000000'; tonal = 0.16; success = '#6ccb5f'; danger = '#ff99a4'; star = '#fce100'
    }
    light = @{
        bg = '#f3f3f3'; text = '#000000@0.9'; muted = '#000000@0.61'; card = '#fbfbfb'; stroke = '#000000@0.1'
        control = '#ffffff@0.8'; hover = '#000000@0.04'; key = '#ffffff'; keyEdge = '#c8c8c8'
        accent = '#005fb8'; onAccent = '#ffffff'; tonal = 0.1; success = '#0f7b0f'; danger = '#c42b1c'; star = '#c28100'
    }
}

$svg = [Text.StringBuilder]::new()
function Add($s) { [void]$svg.Append($s).Append("`n") }
function N($v) { ([Math]::Round([double]$v, 2)).ToString($inv) }

function Paint($attribute, $color) {
    $hex, $opacity = $color -split '@'
    " $attribute=`"$hex`"" + ($opacity ? " $attribute-opacity=`"$opacity`"" : '')
}
function Rect($x, $y, $w, $h, $r, $fill, $stroke = $null) {
    # A borda do app fica dentro da caixa.
    $i = $stroke ? 0.5 : 0
    $a = "<rect x=`"$(N ($x + $i))`" y=`"$(N ($y + $i))`" width=`"$(N ($w - 2 * $i))`" height=`"$(N ($h - 2 * $i))`" rx=`"$(N ([Math]::Max(0, $r - $i)))`"$(Paint 'fill' $fill)"
    if ($stroke) { $a += Paint 'stroke' $stroke }
    Add "$a/>"
}
function Dot($cx, $cy, $r, $fill) { Add "<circle cx=`"$(N $cx)`" cy=`"$(N $cy)`" r=`"$r`"$(Paint 'fill' $fill)/>" }

$faces = @{}
foreach ($face in @(
        @('Normal', 'Segoe UI Variable Text', 'Normal'), @('SemiBold', 'Segoe UI Variable Text', 'SemiBold'),
        @('Title', 'Segoe UI Variable Display', 'SemiBold'), @('Icon', 'Segoe Fluent Icons', 'Normal'))) {
    $faces[$face[0]] = [Windows.Media.Typeface]::new(
        [Windows.Media.FontFamily]::new("$($face[1]), Segoe UI"), [Windows.FontStyles]::Normal,
        [Windows.FontWeights]::($face[2]), [Windows.FontStretches]::Normal)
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
    $baseline = $cy - $ft.Height / 2 + $ft.Baseline
    $uses = [Text.StringBuilder]::new()
    for ($k = 0; $k -lt $text.Length; $k++) {
        $char = $text[$k]
        if ($char -eq ' ') { continue }
        # Posição pela largura do prefixo, para manter o espaçamento entre pares de letras.
        $gx = (Measure-Label $text.Substring(0, $k + 1) $em $weight) - (Measure-Label "$char" $em $weight)
        [void]$uses.Append("<use href=`"#$(Get-Glyph $char $weight)`" x=`"$([Math]::Round($gx).ToString($inv))`"/>")
    }
    Add "<g transform=`"translate($(N $x) $(N $baseline)) scale($(($size / $em).ToString('0.####', $inv)))`"$(Paint 'fill' $fill)>$uses</g>"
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

# Nome do ícone em src/ui/widgets.rs
$iconCodes = @{}
foreach ($m in [regex]::Matches((Get-Content (Join-Path $root 'src\ui\widgets.rs') -Raw), 'const (\w+): &str = "\\u\{(\w+)\}"')) {
    $iconCodes[$m.Groups[1].Value] = [string][char][Convert]::ToInt32($m.Groups[2].Value, 16)
}
function Icon($name, $cx, $cy, $size, $color) {
    Label $iconCodes[$name] $cx $cy $size $color 'Icon' 'middle'
}

# Mesmas conexões fictícias de examples/screenshot.rs
$cards = @(
    @{ name = 'INFRA-DC01-AD'; group = 'Infraestrutura'; host = '192.168.10.10'; user = 'CORP\admin_infra'; badges = @('Admin'); tag = '#ad'; fav = $true; last = '21/09 11:13'; ping = '4 ms' }
    @{ name = 'PRD-APP-SERVER-01'; group = 'Produção'; host = '10.0.1.15'; user = 'CORP\administrator'; badges = @('Vários monitores', 'Unidades'); tag = '#web'; fav = $true; last = '21/09 13:13'; ping = '9 ms' }
    @{ name = 'PRD-SQL-NODE1'; group = 'Produção'; host = '10.0.1.40'; user = 'CORP\dba_admin'; badges = @('Admin'); tag = '#ad'; fav = $true; last = '20/09 15:46'; ping = '6 ms' }
    @{ name = 'DEV-BUILD-WIN11'; group = 'Desenvolvimento'; host = '192.168.30.50'; user = 'developer'; badges = @('Vários monitores', 'Unidades'); tag = '#web'; fav = $false; last = '21/09 08:26'; ping = '15 ms' }
    @{ name = 'HML-ERP-01'; group = 'Homologação'; host = '172.16.2.100'; user = 'erp_operador'; badges = @('Unidades'); tag = '#web'; fav = $false; last = '20/09 13:00'; ping = '24 ms' }
    @{ name = 'HML-QA-WORKBENCH'; group = 'Homologação'; host = '172.16.2.110'; user = 'tester01'; badges = @(); tag = $null; fav = $false; last = 'Nunca conectado'; ping = $null }
)
$online = @($cards | Where-Object { $_.ping }).Count
$logo = (Get-Content (Join-Path $root 'assets\icon.svg') -Raw) -replace '(?s)^<svg[^>]*>|</svg>\s*$|\r?\n\s*', ''

$dock = (Get-Content (Join-Path $root 'assets\dock-top.svg') -Raw) -replace '(?s)^<svg[^>]*>|</svg>\s*$|\r?\n\s*', ''

function Write-Dashboard($c) {
    Rect 0 0 $W $H 0 $c.bg

    # Barra de título
    Add "<g transform=`"translate(16 11) scale(0.0703)`">$logo</g>"
    Label 'Windows RDP Manager' 46 20 12 $c.text
    Icon 'MINIMIZE' 1005 20 10 $c.text
    Icon 'MAXIMIZE' 1051 20 10 $c.text
    Icon 'CLOSE' 1097 20 10 $c.text

    # Barra lateral
    function Nav($icon, $label, $count, $y) {
        Icon $icon 29 $y 16 $c.text
        Label $label 49 $y 14 $c.text
        if ($null -ne $count) { Label "$count" 231 $y 12 $c.muted 'Normal' 'middle' }
    }
    Rect 8 48 240 36 4 $c.hover
    Rect 9 58 3 16 1.5 $c.accent
    Nav 'MONITOR' 'Todas as conexões' $cards.Count 66
    Nav 'STAR' 'Favoritos' @($cards | Where-Object { $_.fav }).Count 106
    Label 'Grupos' 20 156 14 $c.text 'SemiBold'
    Icon 'ADD' 229.5 156 14 $c.text
    $y = 192
    foreach ($group in ($cards | Group-Object { $_.group } | Sort-Object Name)) {
        Nav 'FOLDER' $group.Name $group.Count $y
        $y += 40
    }
    Nav 'BACKUP' 'Backup e exportação' $null ($H - 146)
    Nav 'SETTINGS' 'Configurações' $null ($H - 106)
    Nav 'INFO' 'Sobre' $null ($H - 66)
    Rect 8 ($H - 40) 240 32 4 $c.control $c.stroke
    Rect 167.7 ($H - 39) 79.3 30 4 $c.hover
    $x = 48.7
    foreach ($option in @('SUN', 'Claro'), @('MOON', 'Escuro'), @('LAPTOP', 'Sistema')) {
        $left = $x - (20 + (Measure-Label $option[1] 12 'Normal')) / 2
        Icon $option[0] ($left + 7) ($H - 24) 14 ($option[0] -eq 'LAPTOP' ? $c.accent : $c.text)
        Label $option[1] ($left + 20) ($H - 24) 12 $c.text
        $x += 79.3
    }

    # Cabeçalho
    Label 'Todas as conexões' 280 67 20 $c.text 'Title'
    Label "$online online · $($cards.Count - $online) offline" 280 90 12 $c.muted
    Rect 807 59 32 32 4 $c.control $c.stroke
    Icon 'REFRESH' 823 75 14 $c.text
    Rect 847 59 32 32 4 $c.control $c.stroke
    Add "<g transform=`"translate(856 68) scale(0.875)`" fill=`"none`"$(Paint 'stroke' $c.text)>$dock</g>"
    Rect 887 59 62 32 4 $c.control $c.stroke
    Rect 888 60 30 30 4 $c.hover
    Icon 'GRID' 903 75 14 $c.accent
    Icon 'LIST' 933 75 14 $c.text
    Rect 957 59 139 32 4 $c.accent
    Icon 'ADD' 977 75 14 $c.onAccent
    Label 'Nova conexão' 992 75.5 14 $c.onAccent 'SemiBold'
    Rect 280 113 816 32 4 $c.control $c.stroke
    Icon 'SEARCH' 298 129 14 $c.muted
    Label 'Buscar conexões' 315 129.5 14 $c.muted
    foreach ($key in @('Ctrl', 1032, 32), @('K', 1068, 21)) {
        Rect $key[1] 119 $key[2] 20 4 $c.keyEdge
        Rect ($key[1] + 1) 120 ($key[2] - 2) 17 3 $c.key
        Label $key[0] ($key[1] + $key[2] / 2) 128.5 11 $c.text 'SemiBold' 'middle'
    }
    Rect 280 159 98 26 13 $c.accent
    Label 'Todas as tags' 329 172 12 $c.onAccent 'Normal' 'middle'
    Rect 384 159 40 26 13 $c.control $c.stroke
    Label 'ad' 404 172 12 $c.text 'Normal' 'middle'
    Rect 430 159 49 26 13 $c.control $c.stroke
    Label 'web' 454.5 172 12 $c.text 'Normal' 'middle'

    # Cards
    for ($n = 0; $n -lt $cards.Count; $n++) {
        $card = $cards[$n]
        $x = 280 + ($n % 3) * 276
        $y = 201.5 + [Math]::Floor($n / 3) * 204.5
        $in = $x + 15
        Rect $x $y 264 192 7 $c.card $c.stroke

        $status = $card.ping ?? 'Offline'
        Dot ($x + 19) ($y + 23) 4 ($card.ping ? $c.success : $c.danger)
        Label $status ($x + 30) ($y + 23) 12 $c.text
        $gx = $x + 38 + (Measure-Label $status 12 'Normal')
        Label '·' $gx ($y + 23) 12 $c.muted 'Normal' 'middle'
        Label $card.group ($gx + 8) ($y + 23) 12 $c.muted
        Icon ($card.fav ? 'STAR_FILLED' : 'STAR') ($x + 213) ($y + 23) 14 ($card.fav ? $c.star : $c.muted)
        Icon 'MORE' ($x + 241) ($y + 23) 14 $c.text

        Label $card.name $in ($y + 57) 16 $c.text 'SemiBold'
        Label $card.host $in ($y + 81) 12 $c.muted
        Label $card.user $in ($y + 100) 12 $c.muted

        $bx = $in
        foreach ($badge in $card.badges) {
            $bw = (Measure-Label $badge 12 'Normal') + 16
            Rect $bx ($y + 120) $bw 21 4 $c.control $c.stroke
            Label $badge ($bx + 8) ($y + 130.5) 12 $c.text
            $bx += $bw + 6
        }
        if ($card.tag) { Label $card.tag $bx ($y + 130.5) 12 $c.muted }

        Label $card.last $in ($y + 165) 12 $c.muted
        Rect ($x + 145) ($y + 151) 104 28 4 "$($c.accent)@$($c.tonal)" "$($c.accent)@0.38"
        Icon 'PLAY' ($x + 165) ($y + 165) 14 $c.accent
        Label 'Conectar' ($x + 180) ($y + 165) 14 $c.accent
    }
}

foreach ($theme in $themes.Keys) {
    $c = $themes[$theme]
    [void]$svg.Clear()
    $glyphs.Clear()
    Add "<svg xmlns=`"http://www.w3.org/2000/svg`" width=`"$W`" height=`"$H`" viewBox=`"0 0 $W $H`" role=`"img`" aria-labelledby=`"t`">"
    Add '<title id="t">Tela principal do Windows RDP Manager com conexões de exemplo</title>'
    Add "<defs><clipPath id=`"win`"><rect width=`"$W`" height=`"$H`" rx=`"8`"/></clipPath></defs>"
    Add '<g clip-path="url(#win)">'
    Write-Dashboard $c
    Add '</g>'
    Add "<rect x=`"0.5`" y=`"0.5`" width=`"$($W - 1)`" height=`"$($H - 1)`" rx=`"7.5`" fill=`"none`" stroke=`"#808080`" stroke-opacity=`"0.5`"/>"
    Add '</svg>'
    $defs = -join ($glyphs.Values | ForEach-Object { "<path id=`"$($_.id)`" d=`"$($_.path)`"/>" })
    [void]$svg.Replace('</defs>', "$defs</defs>")
    $path = [IO.Path]::GetFullPath((Join-Path $OutputDirectory "dashboard-$theme.svg"))
    [IO.File]::WriteAllText($path, $svg.ToString(), [Text.UTF8Encoding]::new($false))
    "SVG salvo: $path ($([Math]::Round((Get-Item $path).Length / 1KB)) KB)"
}
