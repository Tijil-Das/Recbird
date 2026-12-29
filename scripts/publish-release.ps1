param(
    [string]$Version,
    [string]$Notes
)

$ErrorActionPreference = "Stop"

# Read current version from package.json
$pkgPath = "package.json"
$pkg = Get-Content $pkgPath -Raw | ConvertFrom-Json
$currentVersion = $pkg.version

function Bump-Semver([string]$ver, [string]$kind) {
    $parts = $ver.Split('.') | ForEach-Object { [int]$_ }
    switch ($kind) {
        "patch" { return "$($parts[0]).$($parts[1]).$($parts[2] + 1)" }
        "minor" { return "$($parts[0]).$($parts[1] + 1).0" }
        "major" { return "$($parts[0] + 1).0.0" }
        default { return $ver }
    }
}

Write-Host ""
Write-Host "=== Recbird Release Publisher ===" -ForegroundColor Cyan
Write-Host "Current version: v$currentVersion" -ForegroundColor DarkGray

if (-not $Version) {
    $patchVer = Bump-Semver $currentVersion "patch"
    $minorVer = Bump-Semver $currentVersion "minor"
    $majorVer = Bump-Semver $currentVersion "major"

    Write-Host ""
    Write-Host "Select release version:"
    Write-Host "  [1] Patch  (v$patchVer)"
    Write-Host "  [2] Minor  (v$minorVer)"
    Write-Host "  [3] Major  (v$majorVer)"
    Write-Host "  [4] Custom"
    $choice = Read-Host "Choice (1-4)"

    switch ($choice) {
        "1" { $Version = $patchVer }
        "2" { $Version = $minorVer }
        "3" { $Version = $majorVer }
        "4" { $Version = Read-Host "Enter version (e.g. 0.2.0)" }
        default { throw "Invalid choice '$choice'" }
    }
}

$cleanVersion = $Version.TrimStart("v")
$tag = "v$cleanVersion"

if (-not $Notes) {
    if (Test-Path "RELEASE_NOTES.md") {
        $useFile = Read-Host "Found RELEASE_NOTES.md. Use it for release notes? (Y/n)"
        if ($useFile -ne "n" -and $useFile -ne "N") {
            $Notes = Get-Content "RELEASE_NOTES.md" -Raw
        }
    }
    if (-not $Notes) {
        $Notes = Read-Host "Release notes (optional, press Enter to skip)"
    }
}

Write-Host ""
Write-Host "Preparing release $tag..." -ForegroundColor Cyan

# Update package.json
$pkg.version = $cleanVersion
$pkg | ConvertTo-Json -Depth 10 | Set-Content $pkgPath -Encoding UTF8

# Update src-tauri/tauri.conf.json
$tauriConfPath = "src-tauri/tauri.conf.json"
$tauriConf = Get-Content $tauriConfPath -Raw | ConvertFrom-Json
$tauriConf.version = $cleanVersion
$tauriConf | ConvertTo-Json -Depth 10 | Set-Content $tauriConfPath -Encoding UTF8

# Update src-tauri/Cargo.toml
$cargoPath = "src-tauri/Cargo.toml"
$cargoRaw = Get-Content $cargoPath -Raw
$cargoUpdated = $cargoRaw -replace '(?m)^version\s*=\s*"[^"]+"', "version = `"$cleanVersion`""
Set-Content $cargoPath -Value $cargoUpdated -Encoding UTF8

git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml
git commit -m "chore(release): bump version to $tag"

if ($Notes) {
    git tag -a $tag -m "$Notes"
} else {
    git tag -a $tag -m "Release $tag"
}

git push origin main
git push origin $tag

Write-Host ""
Write-Host "Pushed $tag to origin. GitHub Actions is building Recbird-setup.exe." -ForegroundColor Green

$watch = Read-Host "Watch GitHub Actions build progress? (y/N)"
if ($watch -eq "y" -or $watch -eq "Y") {
    Start-Sleep -Seconds 3
    gh run watch --exit-status
}
