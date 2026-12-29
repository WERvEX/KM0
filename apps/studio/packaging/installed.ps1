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
foreach ($path in @($registry, $shortcut, "$folder\km0.exe", "$folder\optional\runner\studio.py", "$folder\Uninstall.exe")) {
    if (!(Test-Path -LiteralPath $path)) { throw "Missing installed component $path" }
}
& "$PSScriptRoot/startup.ps1" -BinaryPath "$folder\km0-studio.exe"
$version = (python "$PSScriptRoot/version.py").Trim()
if ((Get-ItemPropertyValue $registry DisplayVersion) -ne $version) { throw "Wrong installed version" }
# Simulate older installed files and metadata. Do not run any old or downloaded code.
$marker = Join-Path $folder "user-notes.txt"
Set-Content -LiteralPath $marker -Value "keep"
Set-ItemProperty $registry DisplayVersion "2.0.0-preview.1"
$expectedHash = (Get-FileHash "$folder\km0-studio.exe").Hash
Set-Content -LiteralPath "$folder\km0-studio.exe" -Value "old"
$handle = [IO.File]::Open("$folder\km0.exe", "Open", "Read", "None")
try {
    $blocked = Start-Process -FilePath $setup -ArgumentList "/S /UPDATE" -Wait -PassThru
    if ($blocked.ExitCode -eq 0 -or (Get-Content "$folder\km0-studio.exe") -ne "old") {
        throw "Locked upgrade partially replaced files"
    }
} finally { $handle.Dispose() }
$upgrade = Start-Process -FilePath $setup -ArgumentList "/S /UPDATE" -Wait -PassThru
if ($upgrade.ExitCode -ne 0 -or (Get-ItemPropertyValue $registry DisplayVersion) -ne $version -or
    (Get-FileHash "$folder\km0-studio.exe").Hash -ne $expectedHash -or (Get-Content $marker) -ne "keep") {
    throw "Studio upgrade did not restore binaries and preserve unrelated data"
}
& "$PSScriptRoot/startup.ps1" -BinaryPath "$folder\km0-studio.exe"
$uninstall = Start-Process -FilePath "$folder\Uninstall.exe" -ArgumentList "/S" -Wait -PassThru
if ($uninstall.ExitCode -ne 0) { throw "Uninstaller failed" }
foreach ($path in @($registry, $shortcut, "$folder\km0.exe", "$folder\km0-studio.exe", "$folder\WebView2Loader.dll", "$folder\optional\runner\studio.py")) {
    if (Test-Path -LiteralPath $path) { throw "Unexpected leftover $path" }
}
if ((Get-Content $marker) -ne "keep") { throw "Uninstaller removed unrelated data" }
Write-Host "Verified portable startup, NSIS install, locked upgrade refusal, replacement, relaunch and uninstall"
