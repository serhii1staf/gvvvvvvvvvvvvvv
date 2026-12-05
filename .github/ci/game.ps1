# «Игра» для CI-теста: окно, которое само считает дошедшие до него клики ЛКМ.
param([int]$X, [int]$Y, [int]$W, [int]$H, [string]$Out)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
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
$script:n = 0
[IO.File]::WriteAllText($Out, '0')
$lbl.Add_MouseDown({
  param($s, $e)
  if ($e.Button -eq [Windows.Forms.MouseButtons]::Left) {
    $script:n++
    $lbl.Text = "+`nклики: $($script:n)"
    [IO.File]::WriteAllText($Out, "$($script:n)")
  }
})
$f.Controls.Add($lbl)
[Windows.Forms.Application]::Run($f)
