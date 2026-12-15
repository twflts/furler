<#
.SYNOPSIS
  合成の履歴ファイル（history.bin）を作る関数。 verify_tools.ps1 と verify_tools_dll_search.ps1 が、ドット読み込みで使う。
  呼ぶ側は、先に $script:Utf8（BOM なしの UTF-8）を定義する。
#>

# CRC-32（IEEE。 多項式 0xEDB88320）。 値は、long（符号なしの 32 ビットの範囲）で扱う。 PowerShell の 0xEDB88320 は、負の int になるため、10 進で書く。
function Get-Crc32([byte[]]$Bytes) {
  $poly = [long]3988292384
  $mask = [long]4294967295
  if (-not $script:CrcTable) {
    $script:CrcTable = New-Object 'long[]' 256
    foreach ($i in 0..255) {
      [long]$c = $i
      foreach ($k in 0..7) { if (($c -band 1) -eq 1) { $c = ($c -shr 1) -bxor $poly } else { $c = $c -shr 1 } }
      $script:CrcTable[$i] = $c
    }
  }
  [long]$crc = $mask
  foreach ($b in $Bytes) { $crc = $script:CrcTable[($crc -bxor $b) -band 0xFF] -bxor ($crc -shr 8) }
  return [uint32]($crc -bxor $mask)
}

# 履歴ファイル（形式は crates\furler-core\src\history\codec.rs）。 エントリは、(パス、実行回数、最終実行日時の UNIX 秒)。
function New-HistoryBytes($Entries) {
  $body = New-Object System.IO.MemoryStream
  foreach ($e in $Entries) {
    $path = $script:Utf8.GetBytes($e.Path)
    $body.Write([BitConverter]::GetBytes([uint16]$path.Length), 0, 2)
    $body.Write($path, 0, $path.Length)
    $body.Write([BitConverter]::GetBytes([uint32]$e.Count), 0, 4)
    $body.Write([BitConverter]::GetBytes([int64]$e.Last), 0, 8)
  }
  $bodyBytes = $body.ToArray()
  $head = New-Object System.IO.MemoryStream
  $head.Write([System.Text.Encoding]::ASCII.GetBytes('FHST'), 0, 4)
  $head.Write([BitConverter]::GetBytes([uint16]1), 0, 2)
  $head.Write([BitConverter]::GetBytes([uint16]0), 0, 2)
  $head.Write([BitConverter]::GetBytes([uint32]@($Entries).Count), 0, 4)
  $head.Write([BitConverter]::GetBytes((Get-Crc32 $bodyBytes)), 0, 4)
  $headBytes = $head.ToArray()
  $all = New-Object System.IO.MemoryStream
  $all.Write($headBytes, 0, $headBytes.Length)
  $all.Write([BitConverter]::GetBytes((Get-Crc32 $headBytes)), 0, 4)
  $all.Write($bodyBytes, 0, $bodyBytes.Length)
  return $all.ToArray()
}
