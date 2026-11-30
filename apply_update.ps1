param(
    [Parameter(Mandatory)][string]$PreviousExe,
    [Parameter(Mandatory)][string]$ExeName,
    [Parameter(Mandatory)][int]$ParentPid
)
$ErrorActionPreference = 'Stop'
$work = [IO.Path]::GetFullPath($PSScriptRoot)
$target = Split-Path -Parent $work
$payload = Join-Path $work 'payload'
$backup = Join-Path $work 'backup'
if ((Split-Path -Leaf $work) -notmatch '^\.autoclick-update-[a-z0-9_-]+$' -or
    $ExeName -ne [IO.Path]::GetFileName($ExeName) -or
    -not [IO.File]::Exists((Join-Path $payload $ExeName))) { exit 1 }

# Only one transaction may replace files in this installation at a time.
$hasher = [Security.Cryptography.SHA256]::Create()
$id = [BitConverter]::ToString($hasher.ComputeHash([Text.Encoding]::UTF8.GetBytes($target.ToUpperInvariant())))
$mutex = [Threading.Mutex]::new($false, "Local\AutoClickTool-$id")
$owned = $false
$clean = $false
$changes = [Collections.Generic.List[object]]::new()
$createdDirs = [Collections.Generic.List[string]]::new()
$newProcess = $null
$exitCode = 1

function Ensure-InstallDirectory([string]$directory) {
    if ($directory -eq $target) { return }
    if (-not $directory.StartsWith($target + '\', [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Invalid install path'
    }
    Ensure-InstallDirectory (Split-Path -Parent $directory)
    if ([IO.Directory]::Exists($directory)) {
        if (([IO.File]::GetAttributes($directory) -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Cannot update a redirected directory: $directory"
        }
    } else {
        [void][IO.Directory]::CreateDirectory($directory)
        $createdDirs.Add($directory)
    }
}

# The onefile bootloader and virus scanner can hold the EXE briefly
# after the Python process exits.
function Move-InstalledFile([string]$source, [string]$destination) {
    for ($attempt = 0; ; $attempt++) {
        try {
            [IO.File]::Move($source, $destination)
            return
        } catch {
            $code = $_.Exception.GetBaseException().HResult -band 0xffff
            if ($code -notin 5, 32, 33 -or $attempt -ge 24) { throw }
            Start-Sleep -Milliseconds 200
        }
    }
}

try {
    try { $owned = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $owned = $true }
    if (-not $owned) { $clean = $true; throw 'Another update is in progress' }
    $parent = Get-Process -Id $ParentPid -ErrorAction SilentlyContinue
    if ($parent -and -not $parent.WaitForExit(60000)) { throw 'Application is still running' }

    # Overlay only files shipped in the archive. Unlisted files, including
    # macros inside subdirectories, stay at their original absolute paths.
    foreach ($file in [IO.Directory]::GetFiles($payload, '*', [IO.SearchOption]::AllDirectories)) {
        $relative = $file.Substring($payload.Length + 1)
        $destination = Join-Path $target $relative
        $saved = Join-Path $backup $relative
        Ensure-InstallDirectory (Split-Path -Parent $destination)
        if ([IO.File]::Exists($destination)) {
            if ($relative -eq 'AutoClickTool_config.json') { continue }
            [void][IO.Directory]::CreateDirectory((Split-Path -Parent $saved))
            Move-InstalledFile $destination $saved
        }
        $change = [pscustomobject]@{ Destination = $destination; Saved = $saved; Installed = $false }
        $changes.Add($change)
        [IO.File]::Move($file, $destination)
        $change.Installed = $true
    }

    $env:AUTOCLICKTOOL_UPDATE_WORK = $work
    $env:PYINSTALLER_RESET_ENVIRONMENT = '1'
    $newProcess = Start-Process -FilePath (Join-Path $target $ExeName) -WorkingDirectory $target -PassThru
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (-not [IO.File]::Exists((Join-Path $work 'ready'))) {
        if ($newProcess.HasExited) { throw 'Updated application exited during startup' }
        if ($timer.Elapsed.TotalSeconds -ge 60) { throw 'Updated application failed to confirm startup' }
        Start-Sleep -Milliseconds 150
    }
    $clean = $true
    $exitCode = 0
} catch {
    $failure = $_.Exception.Message
    Remove-Item Env:AUTOCLICKTOOL_UPDATE_WORK -ErrorAction SilentlyContinue
    if ($owned) {
        # Keep the transaction folder and its backups if recovery itself fails.
        try {
            if ($newProcess -and -not $newProcess.HasExited) {
                # A onefile executable may also have a bootloader child.
                & taskkill.exe /PID $newProcess.Id /T /F *> $null
                if (-not $newProcess.WaitForExit(10000)) { throw 'Cannot stop updated application' }
            }
            for ($i = $changes.Count - 1; $i -ge 0; $i--) {
                $change = $changes[$i]
                if ($change.Installed) { [IO.File]::Delete($change.Destination) }
                if ([IO.File]::Exists($change.Saved)) {
                    [IO.File]::Move($change.Saved, $change.Destination)
                }
            }
            for ($i = $createdDirs.Count - 1; $i -ge 0; $i--) {
                if ([IO.Directory]::GetFileSystemEntries($createdDirs[$i]).Count -eq 0) {
                    [IO.Directory]::Delete($createdDirs[$i])
                }
            }
            if (-not $parent -or $parent.HasExited) {
                $env:PYINSTALLER_RESET_ENVIRONMENT = '1'
                Start-Process -FilePath $PreviousExe -WorkingDirectory (Split-Path -Parent $PreviousExe)
            }
        } catch { $failure += [Environment]::NewLine + $_.Exception.Message }
        [IO.File]::WriteAllText((Join-Path $work 'update-error.txt'), $failure)
    }
} finally {
    if ($owned) { $mutex.ReleaseMutex() }
    $mutex.Dispose()
    # $work is the validated, unique staging folder containing this helper.
    if ($clean) { Remove-Item -LiteralPath $work -Recurse -Force }
}
exit $exitCode
