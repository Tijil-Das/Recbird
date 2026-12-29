param(
    [Parameter(Mandatory = $true)]
    [string]$Version
)

$ErrorActionPreference = "Stop"
$cleanVersion = $Version.TrimStart("v")
$tag = "v$cleanVersion"

Write-Host "Publishing Recbird $tag..." -ForegroundColor Cyan

# Update package.json
$pkgPath = "package.json"
$pkg = Get-Content $pkgPath -Raw | ConvertFrom-Json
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
git tag -a $tag -m "Release $tag"
git push origin main
git push origin $tag

Write-Host "Pushed $tag to origin. GitHub Actions will compile Recbird-setup.exe and publish the release." -ForegroundColor Green
