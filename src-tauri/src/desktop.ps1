# Embedded by Rust. No account, command-line, executable-path or proxy inputs.
# Run without arguments for a read-only probe. Windows PowerShell 5.1 (Appx).
param([ValidateSet('Probe','Prepare','Launch')][string]$Operation = 'Probe')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$sessionId = [Diagnostics.Process]::GetCurrentProcess().SessionId

function Resolve-Desktop($package, $applications) {
    if (!$package -or $package.PackageFamilyName -ine 'OpenAI.Codex_2p2nqsd0c76g0') {
        throw 'not-installed'
    }
    # Auxiliary entries (e.g. Skydive) can share the desktop executable.
    # Validate the canonical registered entry rather than guessing by file name.
    $apps = @($applications | Where-Object { $_.Id -ieq 'App' })
    if ($apps.Count -ne 1 -or $apps[0].Id -cne 'App' -or
        $apps[0].Executable -notmatch '^app[\\/](ChatGPT|Codex)\.exe$') {
        throw 'unknown-manifest'
    }
    $relative = $apps[0].Executable.Replace('/','\')
    [pscustomobject]@{
        AppId = $package.PackageFamilyName + '!' + $apps[0].Id
        Path = [IO.Path]::GetFullPath((Join-Path $package.InstallLocation $relative))
        Name = [IO.Path]::GetFileNameWithoutExtension($relative)
    }
}

function Get-DesktopTarget {
    $package = Get-AppxPackage -Name OpenAI.Codex |
        Where-Object { $_.PackageFamilyName -ieq 'OpenAI.Codex_2p2nqsd0c76g0' } |
        Sort-Object Version -Descending | Select-Object -First 1
    if (!$package) { throw 'not-installed' }
    $manifest = Get-AppxPackageManifest -Package $package.PackageFullName
    $target = Resolve-Desktop $package $manifest.Package.Applications.Application
    if (!(Test-Path -LiteralPath $target.Path -PathType Leaf)) { throw 'unknown-manifest' }
    $target
}

function Get-DesktopProcesses($target) {
    # Deliberately exclude the CLI, app-server, extensions and other user sessions.
    $processes = [Diagnostics.Process]::GetProcessesByName($target.Name)
    foreach ($p in $processes) {
        try {
            if ($p.SessionId -ne $sessionId) { continue }
            $path = $p.MainModule.FileName
            if (!$path) { throw 'cannot-identify' }
            if ($path -ieq $target.Path) { $p }
        } catch {
            if (!$p.HasExited) { throw 'cannot-identify' }
        }
    }
}

function Get-DesktopRoot($processes) {
    if (!$processes) { return }
    $ids = @($processes | ForEach-Object { $_.Id })
    $where = ($ids | ForEach-Object { 'ProcessId=' + [int]$_ }) -join ' OR '
    $rows = @(Get-CimInstance -ClassName Win32_Process -Filter $where -Property ProcessId,ParentProcessId)
    $roots = @($rows | Where-Object { $ids -notcontains $_.ParentProcessId })
    if ($roots.Count -ne 1) { throw 'cannot-identify' }
    $processes | Where-Object { $_.Id -eq $roots[0].ProcessId }
}

function Initialize-RestartManager {
    if ('CodexDeck.Desktop' -as [type]) { return }
    Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;

namespace CodexDeck {
    public static class Desktop {
        [StructLayout(LayoutKind.Sequential)]
        private struct UniqueProcess {
            public uint pid;
            public System.Runtime.InteropServices.ComTypes.FILETIME created;
        }
        [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
        [DllImport("rstrtmgr.dll", ExactSpelling=true, CharSet=CharSet.Unicode)]
        private static extern int RmStartSession(out uint session, uint flags, StringBuilder key);
        [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
        [DllImport("rstrtmgr.dll")]
        private static extern int RmRegisterResources(uint session, uint files, IntPtr names,
            uint count, [In] UniqueProcess[] apps, uint services, IntPtr serviceNames);
        [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
        [DllImport("rstrtmgr.dll")]
        private static extern int RmShutdown(uint session, uint flags, IntPtr callback);
        [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
        [DllImport("rstrtmgr.dll")]
        private static extern int RmEndSession(uint session);

        public static int RequestExit(uint pid, long started) {
            uint session;
            var result = RmStartSession(out session, 0, new StringBuilder(33));
            if (result != 0) return result;
            try {
                var app = new UniqueProcess { pid = pid };
                app.created.dwLowDateTime = unchecked((int)started);
                app.created.dwHighDateTime = (int)(started >> 32);
                result = RmRegisterResources(session, 0, IntPtr.Zero, 1, new [] {app}, 0, IntPtr.Zero);
                // No RmForceShutdown flag. The app can decline; never kill a PID.
                return result != 0 ? result : RmShutdown(session, 0, IntPtr.Zero);
            } finally {
                RmEndSession(session);
            }
        }
    }
}
"@
}

function Request-DesktopExit($target, $main) {
    Initialize-RestartManager
    $main.Refresh()
    if ($main.HasExited) { return }
    if ($main.MainModule.FileName -ine $target.Path -or $main.SessionId -ne $sessionId) {
        throw 'cannot-identify'
    }
    # The creation FILETIME protects against PID reuse.
    $rc = [CodexDeck.Desktop]::RequestExit($main.Id, $main.StartTime.ToFileTimeUtc())
    if ($rc -ne 0 -and !$main.HasExited) { throw 'close-declined' }
}

function Open-Desktop($target) {
    $shell = Join-Path $env:SystemRoot 'explorer.exe'
    Start-Process -FilePath $shell -ArgumentList ('shell:AppsFolder\' + $target.AppId) | Out-Null
}

function Invoke-Desktop($operation, $target) {
    $all = @(Get-DesktopProcesses $target)
    if ($operation -eq 'Probe') {
        $root = Get-DesktopRoot $all
        return [pscustomobject]@{
            AppId = $target.AppId
            Executable = $target.Name
            Running = $null -ne $root
            Visible = $null -ne $root -and $root.MainWindowHandle -ne [IntPtr]::Zero
        } | ConvertTo-Json -Compress
    }
    if (Test-Path Env:CODEX_DECK_FIXTURE_ROOT) { throw 'fixture' }
    if ($operation -eq 'Prepare') {
        if (!$all.Count) { return 'closed' }
        $main = Get-DesktopRoot $all
        if (!$main) { throw 'cannot-identify' }
        Request-DesktopExit $target $main
        $watch = [Diagnostics.Stopwatch]::StartNew()
        do {
            if (!(Get-DesktopProcesses $target)) { return 'stopped' }
            Start-Sleep -Milliseconds 200
        } while ($watch.Elapsed.TotalSeconds -lt 10)
        throw 'close-declined'
    }
    if ($operation -ne 'Launch') { throw 'unknown-operation' }
    if ($all.Count) { throw 'already-open' }
    Open-Desktop $target
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $visible = @(Get-DesktopProcesses $target | Where-Object {
            $_.MainWindowHandle -ne [IntPtr]::Zero
        })
        if ($visible.Count) { return 'started' }
        Start-Sleep -Milliseconds 250
    } while ($watch.Elapsed.TotalSeconds -lt 25)
    throw 'not-verified'
}

try {
    Invoke-Desktop $Operation (Get-DesktopTarget)
} catch {
    # Only a fixed error code crosses the IPC boundary.
    $codes = @('not-installed','unknown-manifest','cannot-identify','close-declined',
               'already-open','not-verified','fixture')
    if ($codes -contains $_.Exception.Message) { Write-Output $_.Exception.Message }
    else { Write-Output 'desktop-error' }
    exit 1
}
