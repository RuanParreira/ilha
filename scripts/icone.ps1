# Gera o ícone da ilha (apps/ilha-windows/assets/ilha.ico), desenhado do zero
# com System.Drawing: quadrado azul, a ilha como cápsula preta e um ponto verde.
# Uso: .\scripts\icone.ps1 [-Out <arquivo.ico>] [-Preview <prefixo dos PNGs>]

param([string] $Out = (Join-Path (Split-Path -Parent $PSScriptRoot) "apps\ilha-windows\assets\ilha.ico"), [string] $Preview)
Add-Type -AssemblyName System.Drawing

function Round-Rect($g, $brush, [float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $g.FillPath($brush, $p)
}

$sizes = 16, 24, 32, 48, 64, 128, 256
$pngs = foreach ($s in $sizes) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.Clear([System.Drawing.Color]::Transparent)
    $k = $s / 256.0
    # Fundo: quadrado arredondado azul em degradê.
    $rect = New-Object System.Drawing.RectangleF 0, 0, $s, $s
    $bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, ([System.Drawing.Color]::FromArgb(255, 92, 170, 255)), ([System.Drawing.Color]::FromArgb(255, 38, 110, 230)), 90
    Round-Rect $g $bg 0 0 $s $s (56 * $k)
    # A ilha: cápsula preta no alto, com um ponto verde à direita.
    $pillW = 176 * $k; $pillH = 60 * $k
    $px = ($s - $pillW) / 2; $py = 70 * $k
    Round-Rect $g ([System.Drawing.Brushes]::Black) $px $py $pillW $pillH ($pillH / 2)
    $dot = 22 * $k
    $green = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 60, 220, 110))
    $g.FillEllipse($green, $px + $pillW - $pillH / 2 - $dot / 2, $py + ($pillH - $dot) / 2, $dot, $dot)
    # Barra clara embaixo: o conteúdo que a ilha mostra ao abrir.
    $white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(200, 255, 255, 255))
    Round-Rect $g $white (60 * $k) (160 * $k) (136 * $k) (22 * $k) (11 * $k)
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}

# ICO com entradas PNG (aceito desde o Windows Vista).
$fs = [System.IO.File]::Create($Out)
$w = New-Object System.IO.BinaryWriter $fs
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $b = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$b); $w.Write([byte]$b); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Dispose()
if ($Preview) { for ($i = 0; $i -lt $sizes.Count; $i++) { [System.IO.File]::WriteAllBytes("$Preview-$($sizes[$i]).png", $pngs[$i]) } }
