<#
.SYNOPSIS
  Mostra por que o Windows remoto não cria o dispositivo "Áudio Remoto".
.DESCRIPTION
  Execute DENTRO da sessão remota (Windows PowerShell 5.1 ou 7), de preferência como administrador,
  para ler os logs. Somente leitura: não altera nada. Não mostra nomes de usuário, máquina ou IP.
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\diagnose-remote-audio.ps1
#>
$ErrorActionPreference = 'Continue'
function Title($t) { "`n=== $t ===" }
# Primeira linha da mensagem, sem IP, nome da máquina ou do usuário.
function Clean($message) {
    $m = ($message -split "`r?`n")[0] -replace '\b\d{1,3}(\.\d{1,3}){3}(:\d+)?', '<ip>' -replace '\[[0-9a-fA-F:%]+\](:\d+)?', '<ip>'
    foreach ($n in $env:COMPUTERNAME, $env:USERNAME, $env:USERDOMAIN, $env:CLIENTNAME) {
        if ($n) { $m = $m -replace [regex]::Escape($n), '<nome>' }
    }
    $m
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class RdpAudioDiag {
    [DllImport("winmm.dll")] public static extern uint waveOutGetNumDevs();
    [DllImport("winmm.dll")] public static extern uint waveInGetNumDevs();
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
    [DllImport("wtsapi32.dll", CharSet = CharSet.Unicode)]
    static extern bool WTSQuerySessionInformationW(IntPtr server, int session, int cls, out IntPtr buf, out int len);
    [DllImport("wtsapi32.dll")] static extern void WTSFreeMemory(IntPtr p);
    public static int Query(int cls, bool isShort) {
        IntPtr p; int len;
        if (!WTSQuerySessionInformationW(IntPtr.Zero, -1, cls, out p, out len)) return -1;
        int v = isShort ? Marshal.ReadInt16(p) : Marshal.ReadInt32(p);
        WTSFreeMemory(p);
        return v;
    }
}
'@

Title 'Sistema e sessao'
$os = Get-CimInstance Win32_OperatingSystem
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
"Windows        : $($os.Caption) $($os.Version)  (ProductType $($os.ProductType); 1=cliente, 2/3=servidor)"
"Administrador  : $admin"
"Sessao remota  : $([RdpAudioDiag]::GetSystemMetrics(0x1000) -ne 0)"
"Protocolo      : $([RdpAudioDiag]::Query(16, $true))  (2 = RDP, 0 = console)"
"Build cliente  : $([RdpAudioDiag]::Query(9, $false))"
"Dispositivos   : saida=$([RdpAudioDiag]::waveOutGetNumDevs()) entrada=$([RdpAudioDiag]::waveInGetNumDevs())"
if ($os.ProductType -ne 1) {
    # Sem a função RDSH, o Windows Server só aceita sessões administrativas, que não recebem o microfone.
    $ts = Get-CimInstance -Namespace root/cimv2/TerminalServices Win32_TerminalServiceSetting -ErrorAction SilentlyContinue
    $mode = if (-not $ts) { 'desconhecido (execute como administrador)' } elseif ($ts.TerminalServerMode -eq 1) { 'RDSH instalado' } else { 'administrativo, sem RDSH: microfone indisponivel' }
    "Modo servidor  : $mode"
}

Title 'Servicos'
foreach ($n in 'Audiosrv', 'AudioEndpointBuilder', 'TermService', 'UmRdpService') {
    $s = Get-CimInstance Win32_Service -Filter "Name='$n'"
    if ($s) { '{0,-21} {1,-8} inicio={2}' -f $n, $s.State, $s.StartMode } else { "$n NAO EXISTE" }
}

Title 'Politicas e configuracao (1 = bloqueado)'
$keys = [ordered]@{
    'Politica (maquina)' = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services'
    'Politica (usuario)' = 'HKCU:\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services'
    'RDP-Tcp'            = 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp'
}
foreach ($k in $keys.Keys) {
    $p = Get-ItemProperty $keys[$k] -ErrorAction SilentlyContinue
    foreach ($v in 'fDisableCam', 'fDisableAudioCapture', 'fDisableCdm', 'fDisableCpm') {
        $x = if ($p -and $null -ne $p.$v) { $p.$v } else { '(nao definido)' }
        '{0,-20} {1,-21} {2}' -f $k, $v, $x
    }
}

Title 'Componentes de audio remoto'
foreach ($f in 'rdpendp.dll', 'audiosrv.dll', 'umrdp.dll', 'drivers\rdpdr.sys', 'drivers\rdpbus.sys') {
    '{0,-20} {1}' -f $f, (Test-Path "$env:SystemRoot\System32\$f")
}
$bus = Get-CimInstance Win32_PnPEntity -Filter "Service='rdpbus'"
"Barramento RDP       $(if ($bus) { "$($bus.Status) erro=$($bus.ConfigManagerErrorCode)" } else { 'AUSENTE' })"

Title 'Canais abertos na conexao mais recente'
$log = 'Microsoft-Windows-RemoteDesktopServices-RdpCoreTS/Operational'
try {
    $ev = @(Get-WinEvent -LogName $log -MaxEvents 1500 -ErrorAction Stop)
    $start = $ev | Where-Object Id -eq 131 | Select-Object -First 1
    $ev | Where-Object { (-not $start -or $_.TimeCreated -ge $start.TimeCreated) -and $_.Id -notin 72, 131 } |
        Sort-Object TimeCreated | Select-Object -First 120 |
        ForEach-Object {
            '{0:HH:mm:ss} {1,4} {2}' -f $_.TimeCreated, $_.Id, (Clean $_.Message)
        }
} catch { "Nao foi possivel ler ${log}: $($_.Exception.Message) (execute como administrador)" }

Title 'Avisos e erros recentes'
foreach ($l in 'Microsoft-Windows-Audio/Operational', 'Microsoft-Windows-TerminalServices-PnPDevices/Admin',
    'Microsoft-Windows-TerminalServices-PnPDevices/Operational', 'Microsoft-Windows-TerminalServices-LocalSessionManager/Operational') {
    try {
        Get-WinEvent -FilterHashtable @{ LogName = $l; Level = 1, 2, 3 } -MaxEvents 5 -ErrorAction Stop |
            ForEach-Object { '{0:dd/MM HH:mm} {1} {2}' -f $_.TimeCreated, $_.Id, (Clean $_.Message) }
    } catch { "${l}: nada encontrado ou sem acesso" }
}
