param(
    [string]$Version,
    [string]$Notes
)

$ErrorActionPreference = "Stop"

function Bump-Semver([string]$ver, [string]$kind) {
    $parts = $ver.Split('.') | ForEach-Object { [int]$_ }
    switch ($kind) {
        "patch" { return "$($parts[0]).$($parts[1]).$($parts[2] + 1)" }
        "minor" { return "$($parts[0]).$($parts[1] + 1).0" }
        "major" { return "$($parts[0] + 1).0.0" }
        default { return $ver }
    }
}

try {
    $pkgPath = "package.json"
    $pkg = Get-Content $pkgPath -Raw | ConvertFrom-Json
    $currentVersion = $pkg.version

    Clear-Host
    Write-Host ""
    Write-Host "  ██████╗ ███████╗ ██████╗██████╗ ██╗██████╗ ██████╗ " -ForegroundColor Yellow
    Write-Host "  ██╔══██╗██╔════╝██╔════╝██╔══██╗██║██╔══██╗██╔══██╗" -ForegroundColor Yellow
    Write-Host "  ██████╔╝█████╗  ██║     ██████╔╝██║██████╔╝██║  ██║" -ForegroundColor Yellow
    Write-Host "  ██╔══██╗██╔══╝  ██║     ██╔══██╗██║██╔══██╗██║  ██║" -ForegroundColor Yellow
    Write-Host "  ██║  ██║███████╗╚██████╗██████╔╝██║██║  ██║██████╔╝" -ForegroundColor Yellow
    Write-Host "  ╚═╝  ╚═╝╚══════╝ ╚═════╝╚═════╝ ╚═╝╚═╝  ╚═╝╚═════╝ " -ForegroundColor Yellow
    Write-Host "                 Release Publisher CLI               " -ForegroundColor DarkYellow
    Write-Host ""
    Write-Host "  Current version : v$currentVersion" -ForegroundColor Gray
    Write-Host "  Repository      : Tijil-Das/Recbird" -ForegroundColor Gray
    Write-Host ""

    if (-not $Version) {
        $patchVer = Bump-Semver $currentVersion "patch"
        $minorVer = Bump-Semver $currentVersion "minor"
        $majorVer = Bump-Semver $currentVersion "major"

        Write-Host "Select release bump:" -ForegroundColor White
        Write-Host "  [1] Patch  -> v$patchVer" -ForegroundColor Green
        Write-Host "  [2] Minor  -> v$minorVer" -ForegroundColor Yellow
        Write-Host "  [3] Major  -> v$majorVer" -ForegroundColor Red
        Write-Host "  [4] Custom" -ForegroundColor Cyan
        Write-Host ""
        $choice = Read-Host "Choice (1-4)"

        switch ($choice) {
            "1" { $Version = $patchVer }
            "2" { $Version = $minorVer }
            "3" { $Version = $majorVer }
            "4" { $Version = Read-Host "Enter version (e.g. 1.0.0)" }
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
    Write-Host "[1/4] Bumping version to $tag..." -ForegroundColor Cyan
    $utf8NoBom = [System.Text.UTF8Encoding]::new($false)

    $pkg.version = $cleanVersion
    [System.IO.File]::WriteAllText((Resolve-Path $pkgPath), ($pkg | ConvertTo-Json -Depth 10), $utf8NoBom)

    $tauriConfPath = "src-tauri/tauri.conf.json"
    $tauriConf = Get-Content $tauriConfPath -Raw | ConvertFrom-Json
    $tauriConf.version = $cleanVersion
    [System.IO.File]::WriteAllText((Resolve-Path $tauriConfPath), ($tauriConf | ConvertTo-Json -Depth 10), $utf8NoBom)

    $cargoPath = "src-tauri/Cargo.toml"
    $cargoRaw = Get-Content $cargoPath -Raw
    $cargoUpdated = $cargoRaw -replace '(?m)^version\s*=\s*"[^"]+"', "version = `"$cleanVersion`""
    [System.IO.File]::WriteAllText((Resolve-Path $cargoPath), $cargoUpdated, $utf8NoBom)

    Write-Host "[2/4] Committing and tagging $tag..." -ForegroundColor Cyan
    git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml
    git commit -m "chore(release): bump version to $tag"
    if ($LASTEXITCODE -ne 0) { throw "git commit failed (exit code $LASTEXITCODE)" }

    if ($Notes) {
        git tag -a $tag -m "$Notes"
    } else {
        git tag -a $tag -m "Release $tag"
    }
    if ($LASTEXITCODE -ne 0) { throw "git tag failed (exit code $LASTEXITCODE)" }

    Write-Host "[3/4] Pushing main and $tag to origin..." -ForegroundColor Cyan
    git push origin main
    if ($LASTEXITCODE -ne 0) { throw "git push origin main failed (exit code $LASTEXITCODE)" }
    git push origin $tag
    if ($LASTEXITCODE -ne 0) { throw "git push origin $tag failed (exit code $LASTEXITCODE)" }

    Write-Host "[4/4] Waiting for GitHub Actions Release Build..." -ForegroundColor Cyan
    $watch = Read-Host "Watch build live? (Y/n)"
    if ($watch -ne "n" -and $watch -ne "N") {
        $prevPref = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        $runId = $null
        for ($i = 0; $i -lt 15; $i++) {
            Start-Sleep -Seconds 2
            $runId = gh run list --branch $tag --workflow release.yml --limit 1 --json databaseId --jq '.[0].databaseId' 2>$null
            if ($runId) { break }
        }
        if ($runId) {
            gh run watch $runId --exit-status
            $watchExit = $LASTEXITCODE
            $ErrorActionPreference = $prevPref
            if ($watchExit -eq 0) {
                Write-Host ""
                Write-Host "Release $tag published!" -ForegroundColor Green
                Write-Host "Installer: https://github.com/Tijil-Das/Recbird/releases/latest/download/Recbird-setup.exe" -ForegroundColor Gray
            } else {
                Write-Host ""
                Write-Host "[ERROR] GitHub Actions build failed (exit code $watchExit)." -ForegroundColor Red
                $showLog = Read-Host "Show failed step logs? (Y/n)"
                if ($showLog -ne "n" -and $showLog -ne "N") {
                    gh run view $runId --log-failed
                }
            }
        } else {
            $ErrorActionPreference = $prevPref
            Write-Host "Could not find workflow run automatically. Run 'gh run list' to check." -ForegroundColor Yellow
        }
    }
} catch {
    Write-Host ""
    Write-Host "[ERROR] $_" -ForegroundColor Red
} finally {
    Write-Host ""
    Read-Host "Press Enter to exit"
}
