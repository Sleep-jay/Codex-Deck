# Run with Windows PowerShell 5.1. No real process shutdown, launch, or account access.
$ErrorActionPreference = 'Stop'
$path = Join-Path $PSScriptRoot '..\src\desktop.ps1'
$code = Get-Content -LiteralPath $path -Raw
$ast = [scriptblock]::Create($code).Ast
# Only import pure logic and the interop compiler. Deliberately do NOT import the
# actual Request-DesktopExit, Open-Desktop, or Get-DesktopProcesses functions.
foreach ($node in $ast.EndBlock.Statements) {
    if (($node -is [System.Management.Automation.Language.FunctionDefinitionAst]) -and
        $node.Name -in @('Resolve-Desktop','Initialize-RestartManager','Invoke-Desktop')) {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
function Expect($value, $expected) {
    if ($value -ne $expected) { throw "Expected $expected, got $value" }
}
function Expect-Failure([scriptblock]$operation, $expected) {
    $message = 'did-not-fail'
    try { & $operation | Out-Null } catch { $message = $_.Exception.Message }
    Expect $message $expected
}
Initialize-RestartManager
Expect ([bool]('CodexDeck.Desktop' -as [type])) $true
$pkg = [pscustomobject]@{PackageFamilyName='OpenAI.Codex_2p2nqsd0c76g0'; InstallLocation=$env:TEMP}
$apps = @(
    [pscustomobject]@{Id='Host'; Executable='app/resources/codex.exe'},
    [pscustomobject]@{Id='Skydive'; Executable='app/ChatGPT.exe'},
    [pscustomobject]@{Id='App'; Executable='app/ChatGPT.exe'}
)
$target = Resolve-Desktop $pkg $apps
Expect $target.AppId 'OpenAI.Codex_2p2nqsd0c76g0!App'
Expect $target.Name 'ChatGPT'
Expect $target.Path ([IO.Path]::GetFullPath((Join-Path $env:TEMP 'app\ChatGPT.exe')))
Expect-Failure { Resolve-Desktop $pkg $apps[0..1] } 'unknown-manifest'
Expect-Failure { Resolve-Desktop $pkg ($apps + $apps[2]) } 'unknown-manifest'
$apps[2].Executable = 'app\Codex.exe'
Expect (Resolve-Desktop $pkg $apps).Name 'Codex'
$apps[2].Executable = 'app/resources/codex.exe'
Expect-Failure { Resolve-Desktop $pkg $apps } 'unknown-manifest'
$apps[2].Executable = 'app/../ChatGPT.exe'
Expect-Failure { Resolve-Desktop $pkg $apps } 'unknown-manifest'
$pkg.PackageFamilyName = 'Other_2p2nqsd0c76g0'
Expect-Failure { Resolve-Desktop $pkg $apps } 'not-installed'

# All side effects are test doubles isolated in this process.
function Get-DesktopProcesses($target) { if ($script:visible) { $script:mock } }
function Get-DesktopRoot($processes) { $processes }
function Request-DesktopExit($target,$main) {
    if ($script:refused) { throw 'close-declined' }
    $script:visible = $false
}
function Open-Desktop($target) { $script:visible = $true }
$script:mock = [pscustomobject]@{MainWindowHandle=[intptr]1}
$script:visible = $true
$script:refused = $false
if (Test-Path Env:CODEX_DECK_FIXTURE_ROOT) { throw 'Run in a clean test shell.' }
Expect (Invoke-Desktop 'Prepare' $target) 'stopped'
Expect (Invoke-Desktop 'Prepare' $target) 'closed'
Expect (Invoke-Desktop 'Launch' $target) 'started'
Expect-Failure { Invoke-Desktop 'Launch' $target } 'already-open'
$script:refused = $true
Expect-Failure { Invoke-Desktop 'Prepare' $target } 'close-declined'
$env:CODEX_DECK_FIXTURE_ROOT = 'fixture-mode'
try {
    Expect-Failure { Invoke-Desktop 'Prepare' $target } 'fixture'
    Expect-Failure { Invoke-Desktop 'Launch' $target } 'fixture'
} finally {
    Remove-Item Env:CODEX_DECK_FIXTURE_ROOT
}
'PASS: package filtering, desktop identity, interop compilation, lifecycle doubles, fixture guards.'
