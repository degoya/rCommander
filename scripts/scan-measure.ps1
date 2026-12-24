# What the virus protection of a Windows runner of GitHub's answers through AMSI (RC-130-61, the table in
# RC-130-67): ci.yml's job `scan-measure`, started by hand, runs it and nothing else does.
#
# It prints which protections are registered and what state Microsoft Defender says it is in, runs
# rc-scan's ignored measuring tests (crates/rc-scan/src/amsi/measure_tests.rs) as the runner is, switches the
# real-time protection, looks whether that took effect, and measures again. The image is built with
# the protection switched off, so nothing is taken for granted: at the end every question of the
# table has an answer or the reason why it has none.
#
# Usage (PowerShell 7 on a runner, from the repository's root):
#   scripts/scan-measure.ps1 -OutFile <file>
#
# It changes the computer's virus protection and, with RC_SCAN_MEASURE_DISK=throwaway, puts the
# harmless test pattern on its disk: it refuses to run anywhere but on a runner.
#
# Exit: 0 measured, whatever the answers are; 1 a test failed or crashed; 2 not a runner.
param([Parameter(Mandatory)][string]$OutFile)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    Write-Host 'scan-measure.ps1 changes the virus protection: only on a runner of GitHub''s'
    exit 2
}
Set-Content -Path $OutFile -Value $null -Encoding utf8

$script:Failed = $false
# The lines of the measuring tests, for the answers at the end.
$script:Measured = [System.Collections.Generic.List[string]]::new()

# To the log and the file at once, so a hang loses nothing.
function Write-Line([string]$Text) {
    Write-Host $Text
    Add-Content -Path $OutFile -Value $Text -Encoding utf8
}

function Write-Provider {
    $path = 'HKLM:\SOFTWARE\Microsoft\AMSI\Providers'
    $providers = @(Get-ChildItem -Path $path -ErrorAction SilentlyContinue)
    if ($providers.Count -eq 0) { Write-Line 'provider none registered'; return }
    foreach ($provider in $providers) {
        $class = "HKLM:\SOFTWARE\Classes\CLSID\$($provider.PSChildName)"
        $name = (Get-ItemProperty -Path $class -ErrorAction SilentlyContinue).'(default)'
        $dll = (Get-ItemProperty -Path "$class\InprocServer32" -ErrorAction SilentlyContinue).'(default)'
        Write-Line "provider $($provider.PSChildName) name=$name dll=$dll"
    }
}

# Defender's own word, or nothing when it gives none.
function Get-Protection {
    try { Get-MpComputerStatus -ErrorAction Stop } catch { $null }
}

function Write-Protection([string]$State) {
    $status = Get-Protection
    if ($null -eq $status) {
        Write-Line "state=$State Get-MpComputerStatus gave no answer"
        return
    }
    $words = foreach ($name in 'AMServiceEnabled', 'AntivirusEnabled', 'RealTimeProtectionEnabled', 'AMRunningMode',
        'AntivirusSignatureVersion', 'AntivirusSignatureLastUpdated') { "$name=$($status.$name)" }
    Write-Line "state=$State $($words -join ' ')"
}

# Switches the real-time protection and waits up to a minute for Defender to say so. Every setting
# by itself: one that is refused does not keep the others from being tried. $true when it is so.
function Set-Protection([bool]$On) {
    $off = -not $On
    foreach ($name in 'DisableRealtimeMonitoring', 'DisableScriptScanning', 'DisableIOAVProtection',
        'DisableBehaviorMonitoring', 'DisableArchiveScanning') {
        $setting = @{ $name = $off }
        try { Set-MpPreference @setting -ErrorAction Stop }
        catch { Write-Line "Set-MpPreference -$name $off refused: $($_.Exception.Message)" }
    }
    if ($On) {
        try {
            # The image leaves out both of its disks.
            $left = @((Get-MpPreference -ErrorAction Stop).ExclusionPath | Where-Object { $_ })
            if ($left.Count -gt 0) { Remove-MpPreference -ExclusionPath $left -ErrorAction Stop }
        }
        catch { Write-Line "the excluded folders stay: $($_.Exception.Message)" }
        $policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Advanced Threat Protection'
        try {
            if (Test-Path $policy) {
                Set-ItemProperty -Path $policy -Name 'ForceDefenderPassiveMode' -Value 0 -Type DWord
            }
        }
        catch { Write-Line "the passive mode stays: $($_.Exception.Message)" }
    }
    foreach ($attempt in 1..12) {
        $status = Get-Protection
        if ($null -ne $status -and $status.RealTimeProtectionEnabled -eq $On) { return $true }
        Start-Sleep -Seconds 5
    }
    return $false
}

# One test in a process of its own; its lines go to the file.
function Invoke-Test([string]$Name, [string[]]$Options) {
    $output = @(& cargo test --locked -p rc-scan --lib -- "amsi::windows::$Name" --exact --nocapture @Options)
    $status = $LASTEXITCODE
    $output | ForEach-Object { Write-Host $_ }
    foreach ($line in $output) {
        if ($line -match 'scan-measure (state=.*)$') {
            Write-Line $Matches[1]
            $script:Measured.Add($Matches[1])
        }
    }
    # A name that matches no test is green too.
    $ran = @($output | Where-Object { $_ -match '^running 1 test$' }).Count -eq 1
    if ($status -ne 0 -or -not $ran) {
        Write-Line "FAILED $Name (exit $status, ran: $ran)"
        $script:Failed = $true
    }
}

function Invoke-Measurement([string]$State) {
    $env:RC_SCAN_MEASURE_STATE = $State
    Invoke-Test 'measure::the_pattern_and_a_harmless_text' '--ignored'
}

# The verdict of a line, or nothing when there is none.
function Get-Verdict([string]$State, [string]$What) {
    foreach ($line in $script:Measured) {
        if ($line -match "^state=$State what=$What .*hresult=(\S+) amsi=(\S+) verdict=(\S+) ms=(\S+)$") {
            return "verdict=$($Matches[3]) amsi=$($Matches[2]) hresult=$($Matches[1]) ms=$($Matches[4])"
        }
    }
    return $null
}

Write-Line "runner $([System.Environment]::OSVersion.VersionString) image=$env:ImageOS $env:ImageVersion"
Write-Provider

# The state it is found in, and the two it is known to be in: the name of a state or why there is none.
$on = $null
$off = $null
Write-Protection 'found'
$found = Get-Protection
Invoke-Measurement 'found'
if ($null -ne $found -and $found.RealTimeProtectionEnabled -eq $true) { $on = 'found' }
if ($null -ne $found -and $found.RealTimeProtectionEnabled -eq $false) { $off = 'found' }
if ($null -eq $on) {
    if (Set-Protection $true) { $on = 'on' }
    else { Write-Line 'the real-time protection could not be switched on' }
    Write-Protection 'on'
    # Also where it did not take effect: what is answered then is worth a line.
    if ($null -ne $on) { Invoke-Measurement 'on' } else { Invoke-Measurement 'on-refused' }
}

# The large archives and the file on the disk, once, in the state that says most.
$large = if ($null -ne $on) { $on } else { 'found' }
$env:RC_SCAN_MEASURE_STATE = $large
foreach ($mib in 1, 25, 100, 500, 1024) {
    $free = [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1KB)
    Write-Line "free memory before $mib MiB: $free MiB"
    $env:RC_SCAN_MEASURE_MIB = "$mib"
    Invoke-Test 'measure::an_archive_with_the_pattern' '--ignored'
}
if ($null -ne $on) { Invoke-Test 'measure::a_file_with_the_pattern_on_the_disk' '--ignored' }

# Only a computer found with its protection on has not been measured without it yet.
if ($null -eq $off) {
    if (Set-Protection $false) { $off = 'off' }
    else { Write-Line 'the real-time protection could not be switched off' }
    Write-Protection 'off'
    if ($null -ne $off) { Invoke-Measurement 'off' }
}
Invoke-Test 'tests::amsi_is_in_the_process_only_after_the_first_question' @()
$loading = if ($script:Failed) { 'see the lines above, a test failed' } else { 'answered: not in the test process before a question' }

$never = 'NOT ANSWERED'
Write-Line ''
Write-Line 'The questions of RC-130-67:'
$with = if ($null -ne $on) { Get-Verdict $on 'pattern' }
if ($null -ne $with) { Write-Line "1 protection on, pattern in memory: answered: $with; the message on the screen: $never, nobody sees it" }
else { Write-Line "1 protection on, pattern in memory: $never, the real-time protection was not on or the test failed" }
$without = if ($null -ne $off) { Get-Verdict $off 'pattern' }
if ($null -ne $without) { Write-Line "2 protection off, pattern in memory: answered: $without" }
else { Write-Line "2 protection off, pattern in memory: $never, Defender did not say that it was off or the test failed" }
$disk = @($script:Measured | Where-Object { $_ -match "^state=$large what=disk (write|waited)=" })
if ($disk.Count -gt 0) { Write-Line '3 pattern on the disk: answered in the lines what=disk above; the list in the window: NOT ANSWERED' }
else { Write-Line "3 pattern on the disk: $never, the real-time protection was not on or the test failed" }
$finds = $with -like 'verdict=finding *'
foreach ($mib in 1, 25, 100, 500, 1024) {
    $answer = Get-Verdict $large "zip-$mib"
    if ($null -eq $answer) { Write-Line "4 archive of $mib MiB: $never, the test failed" }
    elseif ($finds) { Write-Line "4 archive of $mib MiB: answered: $answer" }
    else { Write-Line "4 archive of $mib MiB: a limit is $never, the pattern alone was no finding either; time and code: $answer" }
}
Write-Line "5 a file only in OneDrive's cloud: $never, no OneDrive here"
Write-Line "6 another virus protection: $never, only the registered ones are listed above"
Write-Line "7 a file another program holds: $never here, an ordinary Windows test of RC-130-62"
Write-Line "8 amsi.dll without a question: $loading; the running window and the package: $never"
Write-Line "Windows 10 and 11: $never, this runner is a Windows Server"
if ($script:Failed) { exit 1 }
exit 0
