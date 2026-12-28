# Run only in the disposable GitHub-hosted Windows image.
$ErrorActionPreference = "Stop"
if ($env:GITHUB_ACTIONS -ne "true" -or $env:KM0_RUNNER_ENVIRONMENT -ne "github-hosted") {
    throw "This smoke test requires a disposable hosted runner"
}
$folder = Join-Path $env:LOCALAPPDATA "Programs\KM0 Studio"
$registry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\KM0Studio"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "KM0 Studio.lnk"
if ((Test-Path $folder) -or (Test-Path $registry) -or (Test-Path $shortcut)) {
    throw "Refusing to replace an existing installation"
}
$portable = Join-Path $env:RUNNER_TEMP "Studio portable"
Expand-Archive -LiteralPath "./studio-Windows-x64.zip" -DestinationPath $portable
& "$PSScriptRoot/startup.ps1" -BinaryPath (Join-Path $portable "km0-studio.exe")
$setup = Resolve-Path "./studio-Windows-x64.exe"
$installer = Start-Process -FilePath $setup -ArgumentList "/S" -Wait -PassThru
if ($installer.ExitCode -ne 0) { throw "Studio installation failed" }
foreach ($path in @($registry, $shortcut, "$folder\km0.exe", "$folder\Uninstall.exe")) {
    if (!(Test-Path -LiteralPath $path)) { throw "Missing installed component $path" }
}
& "$PSScriptRoot/startup.ps1" -BinaryPath "$folder\km0-studio.exe"
$uninstall = Start-Process -FilePath "$folder\Uninstall.exe" -ArgumentList "/S" -Wait -PassThru
if ($uninstall.ExitCode -ne 0) { throw "Uninstaller failed" }
foreach ($path in @($registry, $shortcut, "$folder\km0.exe", "$folder\km0-studio.exe", "$folder\WebView2Loader.dll")) {
    if (Test-Path -LiteralPath $path) { throw "Unexpected leftover $path" }
}
Write-Host "Verified portable startup, silent NSIS install, installed startup and uninstall"
