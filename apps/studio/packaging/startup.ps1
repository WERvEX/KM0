# Execute the Studio GUI in a disposable Git project on a native Windows runner.
param([string]$BinaryPath = "apps/studio/src-tauri/target/release/km0-studio.exe")
$ErrorActionPreference = "Stop"
$project = Join-Path $env:RUNNER_TEMP ("km0 studio sample " + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $project | Out-Null
git -C $project init -q
if ($LASTEXITCODE -ne 0) { throw "Git initialization failed" }
$binary = Resolve-Path -LiteralPath $BinaryPath
$studio = Start-Process -FilePath $binary -WorkingDirectory $project -PassThru
try {
    $deadline = (Get-Date).AddSeconds(60)
    do {
        Start-Sleep -Milliseconds 500
        $studio.Refresh()
        if ($studio.HasExited) { throw "Studio exited with code $($studio.ExitCode)" }
        if ($studio.MainWindowHandle -ne 0 -and $studio.MainWindowTitle -eq "KM0 Studio" -and $studio.Responding) {
            Start-Sleep -Seconds 3
            $studio.Refresh()
            if ($studio.HasExited -or !$studio.Responding) { throw "Studio failed during startup" }
            python "$PSScriptRoot/native-smoke.py" "$project"
            if ($LASTEXITCODE -ne 0) { throw "WebView did not open the expected project" }
            Write-Host "Studio opened a responsive native window"
            break
        }
    } while ((Get-Date) -lt $deadline)
    if ($studio.MainWindowHandle -eq 0 -or $studio.MainWindowTitle -ne "KM0 Studio" -or !$studio.Responding) {
        throw "No responsive Studio window appeared"
    }
    if (!$studio.CloseMainWindow() -or !$studio.WaitForExit(15000)) { throw "Studio did not close normally" }
    if ($studio.ExitCode -ne 0) { throw "Studio closed with code $($studio.ExitCode)" }
} finally {
    if (!$studio.HasExited) { Stop-Process -InputObject $studio -Force }
}
