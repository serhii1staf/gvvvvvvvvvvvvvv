# «Игра» для CI-теста: окно, которое само считает дошедшие до него клики ЛКМ.
param([int]$X, [int]$Y, [int]$W, [int]$H, [string]$Out, [switch]$Anim)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System.Runtime.InteropServices;
public static class K { [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vk); }
"@
$f = New-Object Windows.Forms.Form
$f.Text = 'Game'
$f.StartPosition = 'Manual'
$f.Left = $X; $f.Top = $Y; $f.Width = $W; $f.Height = $H
$f.BackColor = [Drawing.Color]::FromArgb(46, 74, 58)
$lbl = New-Object Windows.Forms.Label
$lbl.Dock = 'Fill'
$lbl.Font = New-Object Drawing.Font('Segoe UI', 30, [Drawing.FontStyle]::Bold)
$lbl.ForeColor = [Drawing.Color]::White
$lbl.TextAlign = 'MiddleCenter'
$lbl.Text = "+`nклики: 0"
$script:n = 0      # клики по сообщениям окна (как видит обычная программа)
$script:p = 0      # клики, замеченные опросом раз в кадр (как видят игры: Roblox, Unity…)
$script:was = $false
$script:k = 0      # нажатия клавиш (KeyDown), для теста «Клики на клавишах» (повтор клавиши)
function Save { [IO.File]::WriteAllText($Out, "$($script:n);$($script:p);$($script:k)") }
Save
$t = New-Object Windows.Forms.Timer
$t.Interval = 16
$t.Add_Tick({
  $down = ([K]::GetAsyncKeyState(1) -band 0x8000) -ne 0
  if ($down -and -not $script:was) { $script:p++; Save }
  $script:was = $down
})
$t.Start()
$lbl.Add_MouseDown({
  param($s, $e)
  if ($e.Button -eq [Windows.Forms.MouseButtons]::Left) {
    $script:n++
    $lbl.Text = "+`nклики: $($script:n)"
    Save
  }
})
$f.KeyPreview = $true
$f.Add_KeyDown({ $script:k++; Save })
$f.Controls.Add($lbl)
if ($Anim) {
  # для теста записи: картинка всё время меняется (как в настоящей игре) + «лента убийств»
  $feed = New-Object Windows.Forms.Label
  $feed.Dock = 'Top'; $feed.Height = 70
  $feed.Font = New-Object Drawing.Font('Segoe UI', 16, [Drawing.FontStyle]::Bold)
  $feed.ForeColor = [Drawing.Color]::White
  $feed.TextAlign = 'MiddleRight'
  $bar = New-Object Windows.Forms.Panel
  $bar.Height = 14; $bar.Width = 120; $bar.Top = 80; $bar.BackColor = [Drawing.Color]::Orange
  $f.Controls.Add($bar); $f.Controls.Add($feed); $bar.BringToFront()
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $a = New-Object Windows.Forms.Timer
  $a.Interval = 33
  $a.Add_Tick({
    $s = $sw.Elapsed.TotalSeconds
    $g = [int](74 + 30 * [Math]::Sin($s * 3))
    $f.BackColor = [Drawing.Color]::FromArgb(46, $g, 58)
    $bar.Left = [int](($f.ClientSize.Width - 120) * (0.5 + 0.5 * [Math]::Sin($s * 2)))
    $k = [int][Math]::Floor($s / 1.5)
    $feed.Text = if ($k -ge 1) { "You  [AK]  Enemy$k    " } else { "" }
    $lbl.Text = if (($s % 1.5) -lt 0.7 -and $k -ge 1) { "ELIMINATED`n+100" } else { "+`nклики: $($script:n)" }
  })
  $a.Start()
}
[Windows.Forms.Application]::Run($f)
