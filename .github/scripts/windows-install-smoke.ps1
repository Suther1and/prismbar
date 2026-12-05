# Release gate: on a clean Windows machine, prove that PrismBar installs, turns off, upgrades
# from the previous public release without hanging, and uninstalls without leaving system hooks.
# Destructive by design. Run it only on throwaway CI machines.
param(
    [Parameter(Mandatory)] [string] $NewSetup,
    [Parameter(Mandatory)] [string] $OldSetup
)

$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Refusing to run outside CI: this script uninstalls PrismBar.' }

$NewSetup = (Resolve-Path $NewSetup).Path
$OldSetup = (Resolve-Path $OldSetup).Path
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
$installDir = Join-Path $env:LOCALAPPDATA 'PrismBar'
$exe = Join-Path $installDir 'prismbar.exe'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PrismBar'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$folderCommandKeys = @(
    'HKCU:\Software\Classes\Folder\shell\open\command',
    'HKCU:\Software\Classes\Folder\shell\explore\command',
    'HKCU:\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command'
)

Add-Type -Namespace Smoke -Name Tray -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
'@

function Get-TrayState {
    $hwnd = [Smoke.Tray]::FindWindow('Shell_TrayWnd', [NullString]::Value)
    if ($hwnd -eq [IntPtr]::Zero) { return 'absent' }
    if ([Smoke.Tray]::IsWindowVisible($hwnd)) { return 'visible' }
    return 'hidden'
}

$trayBaseline = Get-TrayState
Write-Host "Native taskbar before any install: $trayBaseline"

function Invoke-Bounded([string] $File, [string[]] $Arguments, [int] $Seconds) {
    Write-Host "> $File $Arguments"
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit($Seconds * 1000)) {
        Get-Process prismbar -ErrorAction SilentlyContinue | Format-Table Id, Path, StartTime | Out-Host
        $process.Kill()
        throw "HANG: '$File $Arguments' did not finish within $Seconds seconds"
    }
    Write-Host "  exit code $($process.ExitCode)"
    return $process.ExitCode
}

function Invoke-Setup([string] $File, [string[]] $Arguments) {
    $code = Invoke-Bounded $File $Arguments 180
    if ($code -ne 0) { throw "Setup failed with exit code $code" }
}

function Get-DefaultValue([string] $Key) {
    if (-not (Test-Path -LiteralPath $Key)) { return $null }
    return (Get-Item -LiteralPath $Key).GetValue('')
}

function Get-FolderHooks {
    return @($folderCommandKeys | Where-Object { (Get-DefaultValue $_) -like '*prismbar*' })
}

function Get-InstalledVersion {
    return (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion
}

function Get-PrismBarTasks {
    return @(Get-ScheduledTask | Where-Object { $_.TaskName -like 'PrismBar_Autorun*' -or $_.TaskPath -eq '\PrismBar\' })
}

function Assert-Installed([string] $Expected) {
    if (-not (Test-Path $exe)) { throw "prismbar.exe missing after install" }
    $actual = Get-InstalledVersion
    if ($actual -ne $Expected) { throw "Installed version is '$actual', expected '$Expected'" }
    Write-Host "Installed version: $actual"
}

# The app must really run and take over folders by itself; nothing here is faked.
function Start-PrismBar {
    Start-Process -FilePath $exe
    Start-Sleep -Seconds 20
    $alive = @(Get-Process prismbar -ErrorAction SilentlyContinue).Count
    Write-Host "PrismBar processes: $alive, native taskbar: $(Get-TrayState)"
    if ($alive -lt 1) { throw 'PrismBar did not stay running after launch' }
    $hooks = Get-FolderHooks
    if ($hooks.Count -ne $folderCommandKeys.Count) {
        throw "PrismBar registered only $($hooks.Count) of $($folderCommandKeys.Count) folder commands"
    }
}

function Wait-NoPrismBar([int] $Seconds) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while (Get-Process prismbar -ErrorAction SilentlyContinue) {
        if ((Get-Date) -gt $deadline) {
            Get-CimInstance Win32_Process -Filter "Name='prismbar.exe'" | Format-List ProcessId, CommandLine | Out-Host
            throw "PrismBar processes still running after $Seconds seconds"
        }
        Start-Sleep -Seconds 1
    }
}

function Assert-SystemRestored([string] $Stage) {
    $leftovers = @()
    Get-Process prismbar -ErrorAction SilentlyContinue | ForEach-Object { $leftovers += "process still running: $($_.Id)" }
    Get-FolderHooks | ForEach-Object { $leftovers += "folders still open via PrismBar: $_" }
    $tray = Get-TrayState
    if ($tray -ne $trayBaseline) { $leftovers += "native taskbar is '$tray', was '$trayBaseline'" }
    if ($leftovers.Count) { throw "$Stage left traces:`n - $($leftovers -join "`n - ")" }
    Write-Host "$Stage restored the system."
}

# Everything a real user can switch on: autostart and the elevated helper.
function Enable-OptionalHooks {
    $action = New-ScheduledTaskAction -Execute $exe
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
    Register-ScheduledTask -TaskName "PrismBar_Autorun_$env:USERNAME" -Action $action -Trigger $trigger -Force | Out-Null
    # A fresh account may not have the Run key yet; -Force would wipe an existing one.
    if (-not (Test-Path $runKey)) { New-Item -Path $runKey | Out-Null }
    New-ItemProperty -Path $runKey -Name 'PrismBar' -Value "`"$exe`"" -Force | Out-Null

    $code = Invoke-Bounded $exe @('--register-helper') 90
    if ($code -ne 0 -or -not (Get-ScheduledTask -TaskPath '\PrismBar\' -ErrorAction SilentlyContinue)) {
        throw "Elevated helper registration failed (exit code $code)"
    }
}

function Invoke-Uninstall {
    # The NSIS uninstaller relaunches itself from %TEMP%, so poll for the outcome.
    Invoke-Bounded (Join-Path $installDir 'uninstall.exe') @('/S') 120 | Out-Null
    $deadline = (Get-Date).AddSeconds(120)
    while ((Get-Date) -lt $deadline -and (Test-Path $uninstallKey)) { Start-Sleep -Seconds 2 }
    Start-Sleep -Seconds 8
}

function Assert-NothingRegistered {
    $leftovers = @()
    if (Test-Path $exe) { $leftovers += 'prismbar.exe still on disk' }
    if (Test-Path $uninstallKey) { $leftovers += 'still listed in Installed apps' }
    Get-PrismBarTasks | ForEach-Object { $leftovers += "scheduled task left: $($_.TaskPath)$($_.TaskName)" }
    $run = Get-ItemProperty $runKey -ErrorAction SilentlyContinue
    foreach ($name in 'PrismBar', 'TestBar') {
        if ($run.$name) { $leftovers += "autostart Run value left: $name" }
    }
    if ($leftovers.Count) { throw "Uninstall left traces:`n - $($leftovers -join "`n - ")" }
    Write-Host 'Uninstall is clean.'
}

function Uninstall-AndAssertClean {
    Invoke-Uninstall
    Assert-SystemRestored 'Uninstall'
    Assert-NothingRegistered
}

Write-Host '=== 1. Fresh install, run, turn off without uninstalling ==='
Invoke-Setup $NewSetup @('/S')
Assert-Installed $version
Start-PrismBar
# --prepare-update asks the running app to exit through the same routine as "Restore Windows".
Invoke-Bounded $exe @('--prepare-update') 60 | Out-Null
Wait-NoPrismBar 20
Assert-SystemRestored 'Turning PrismBar off'

Write-Host '=== 2. Hard power-off leaves the folder hook: opening a folder must not loop ==='
Start-PrismBar
$saved = @{}
foreach ($key in $folderCommandKeys) { $saved[$key] = Get-DefaultValue $key }
Get-Process prismbar -ErrorAction SilentlyContinue | Stop-Process -Force
Wait-NoPrismBar 20
foreach ($key in $folderCommandKeys) {
    New-Item -Path $key -Force | Out-Null
    Set-Item -LiteralPath $key -Value $saved[$key]
}
Invoke-Bounded $exe @('--open-folder', "`"$env:TEMP`"") 30 | Out-Null
Start-Sleep -Seconds 3
$spawned = @{}
$watch = [Diagnostics.Stopwatch]::StartNew()
while ($watch.Elapsed.TotalSeconds -lt 15) {
    Get-Process prismbar -ErrorAction SilentlyContinue | ForEach-Object { $spawned[$_.Id] = $true }
    Start-Sleep -Milliseconds 50
}
if ($spawned.Count) { throw "Folder opening loops: $($spawned.Count) PrismBar processes kept appearing" }
Write-Host 'Folder opening without a running PrismBar does not loop.'

Write-Host '=== 3. Full uninstall with every optional hook enabled and the app running ==='
Start-PrismBar
Enable-OptionalHooks
Uninstall-AndAssertClean

Write-Host '=== 4. Auto-update from the previous public release (app already closed) ==='
Invoke-Setup $OldSetup @('/S')
Assert-Installed '3.3.2'
Get-Process prismbar -ErrorAction SilentlyContinue | Stop-Process -Force
Invoke-Setup $NewSetup @('/P', '/UPDATE')
Assert-Installed $version

Write-Host '=== 5. Update over a running copy of the new version, then uninstall ==='
Start-PrismBar
Invoke-Setup $NewSetup @('/P', '/UPDATE')
Assert-Installed $version
Uninstall-AndAssertClean

Write-Host '=== 6. Damaged install: executable deleted (antivirus), then uninstall ==='
Invoke-Setup $NewSetup @('/S')
Start-PrismBar
Enable-OptionalHooks
$saved = @{}
foreach ($key in $folderCommandKeys) { $saved[$key] = Get-DefaultValue $key }
Get-Process prismbar -ErrorAction SilentlyContinue | Stop-Process -Force
Wait-NoPrismBar 20
Remove-Item -LiteralPath $exe -Force
foreach ($key in $folderCommandKeys) {
    New-Item -Path $key -Force | Out-Null
    Set-Item -LiteralPath $key -Value $saved[$key]
}
Invoke-Uninstall
Start-Sleep -Seconds 5
Assert-SystemRestored 'Uninstall of a damaged install'
Assert-NothingRegistered

if ($trayBaseline -eq 'absent') {
    Write-Warning 'This runner has no native taskbar: taskbar restoration was NOT verified here.'
}

Write-Host 'All install, turn-off, upgrade and uninstall checks passed.'
