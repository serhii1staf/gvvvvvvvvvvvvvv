# «Игра» для CI-теста: окно, которое само считает дошедшие до него клики ЛКМ.
param([int]$X, [int]$Y, [int]$W, [int]$H, [string]$Out)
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
function Save { [IO.File]::WriteAllText($Out, "$($script:n);$($script:p)") }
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
$f.Controls.Add($lbl)
[Windows.Forms.Application]::Run($f)
