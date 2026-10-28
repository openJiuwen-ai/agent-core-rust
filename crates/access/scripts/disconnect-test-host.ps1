param(
    [Parameter(Mandatory=$true)][int]$HostProcessId,
    [Parameter(Mandatory=$true)][string]$ExpectedExecutable,
    [Parameter(Mandatory=$true)][string]$EvidencePath,
    [switch]$Execute
)
$ErrorActionPreference = 'Stop'
$expected = (Resolve-Path -LiteralPath $ExpectedExecutable).Path
$process = Get-CimInstance Win32_Process -Filter "ProcessId = $HostProcessId"
if (-not $process -or $process.ExecutablePath -ne $expected) { throw 'Test process identity mismatch.' }
$identity = $process.CreationDate
$connections = @(Get-NetTCPConnection -OwningProcess $HostProcessId -State Established -ErrorAction SilentlyContinue |
    Where-Object { $_.LocalAddress -match '^\d+\.\d+\.\d+\.\d+$' -and $_.RemotePort -eq 443 })
if (-not $connections.Count) { throw 'No established IPv4 HTTPS connections owned by this test Host.' }
if (-not $Execute) {
    Write-Host "Dry run: $($connections.Count) HTTPS connections belong to the verified test Host. Use -Execute to reset them."
    return
}
# Reset ONLY the exact verified Host's current IPv4 TCP tuples. No firewall rule,
# network adapter setting, or other process is changed. Administrator rights may be required.
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class JiuwenTcpReset {
    [StructLayout(LayoutKind.Sequential)]
    public struct Row { public uint state, localAddress, localPort, remoteAddress, remotePort; }
    [DllImport("iphlpapi.dll", SetLastError=true)]
    public static extern uint SetTcpEntry(ref Row row);
}
'@
function Convert-Port([int]$Value) {
    return [BitConverter]::ToUInt32([byte[]]@(($Value -shr 8), ($Value -band 255), 0, 0), 0)
}
$results = @()
foreach ($connection in $connections) {
    $current = Get-CimInstance Win32_Process -Filter "ProcessId = $HostProcessId"
    if (-not $current -or $current.ExecutablePath -ne $expected -or $current.CreationDate -ne $identity) { throw 'Test process changed before TCP reset.' }
    $owned = @(Get-NetTCPConnection -OwningProcess $HostProcessId -State Established -ErrorAction SilentlyContinue |
        Where-Object { $_.LocalAddress -eq $connection.LocalAddress -and $_.LocalPort -eq $connection.LocalPort -and $_.RemoteAddress -eq $connection.RemoteAddress -and $_.RemotePort -eq $connection.RemotePort })
    if (-not $owned.Count) { continue }
    $row = New-Object JiuwenTcpReset+Row
    $row.state = 12 # MIB_TCP_STATE_DELETE_TCB
    $row.localAddress = [BitConverter]::ToUInt32([Net.IPAddress]::Parse($connection.LocalAddress).GetAddressBytes(), 0)
    $row.remoteAddress = [BitConverter]::ToUInt32([Net.IPAddress]::Parse($connection.RemoteAddress).GetAddressBytes(), 0)
    $row.localPort = Convert-Port $connection.LocalPort
    $row.remotePort = Convert-Port $connection.RemotePort
    $code = [JiuwenTcpReset]::SetTcpEntry([ref]$row)
    $results += @{local_port=$connection.LocalPort;remote_port=$connection.RemotePort;win32_code=$code}
}
$evidence = @{time=(Get-Date).ToString('o');host_pid=$HostProcessId;executable=$expected;process_started_at=$identity.ToString('o');connections=$results;scope='Only verified test Host TCP connections; no global network change.'}
$evidence | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $EvidencePath -Encoding utf8
if (@($results|Where-Object win32_code -ne 0).Count) { throw 'TCP reset failed; inspect win32_code in evidence. No fallback changes were made.' }
Write-Host "Reset $($results.Count) verified test Host connections. Observe automatic reconnection."
