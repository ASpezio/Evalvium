# Fixed, local-only query; no profile, user arguments, downloads or administrator rights.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$cards = @(Get-CimInstance Win32_VideoController -Property Name,PNPDeviceID | ForEach-Object {
  $model = $_.Name; $pnp = $_.PNPDeviceID; $mem = 0
  try {
    if ($pnp -match '^PCI\\') {
      $driver = (Get-ItemProperty -LiteralPath ("HKLM:\SYSTEM\CurrentControlSet\Enum\"+$pnp) -Name Driver).Driver
      if ($driver -match '^\{4d36e968-e325-11ce-bfc1-08002be10318\}\\[0-9]{4}$') {
        $raw = (Get-ItemProperty -LiteralPath ("HKLM:\SYSTEM\CurrentControlSet\Control\Class\"+$driver) -Name 'HardwareInformation.qwMemorySize').'HardwareInformation.qwMemorySize'
        if ($raw -is [byte[]] -and $raw.Length -eq 8) {$mem=[BitConverter]::ToUInt64($raw,0)}
        elseif ($raw -is [long] -or $raw -is [uint64]) {$mem=[uint64]$raw}
      }
    }
  } catch { }
  [pscustomobject]@{name=$model; mib=[math]::Floor($mem/1MB)}
})
[pscustomobject]@{cards=$cards} | ConvertTo-Json -Compress -Depth 3
