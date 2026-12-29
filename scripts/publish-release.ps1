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
    # Preflight: ensure git and gh are available and authenticated
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    gh auth status 2>&1 | Out-Null
    $ghOk = ($LASTEXITCODE -eq 0)
    $latestPublished = (gh release list --limit 1 --json tagName --jq '.[0].tagName' 2>$null)
    $ErrorActionPreference = $prevPref

    if (-not $ghOk) {
        throw "GitHub CLI (gh) is not authenticated. Run 'gh auth login' first."
    }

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
    Write-Host "  Local version     : v$currentVersion" -ForegroundColor Gray
    Write-Host "  Published release : $(if ($latestPublished) { $latestPublished } else { 'None yet' })" -ForegroundColor Gray
    Write-Host "  Repository        : Tijil-Das/Recbird" -ForegroundColor Gray
    Write-Host ""

    # Use published version as base if local version was bumped by an unpublished attempt
    $baseVersion = if ($latestPublished) { $latestPublished.TrimStart("v") } else { $currentVersion }

    if (-not $Version) {
        $patchVer = Bump-Semver $baseVersion "patch"
        $minorVer = Bump-Semver $baseVersion "minor"
        $majorVer = Bump-Semver $baseVersion "major"

        Write-Host "Select release version:" -ForegroundColor White
        Write-Host "  [1] Patch  -> v$patchVer" -ForegroundColor Green
        Write-Host "  [2] Minor  -> v$minorVer" -ForegroundColor Yellow
        Write-Host "  [3] Major  -> v$majorVer" -ForegroundColor Red
        Write-Host "  [4] Custom" -ForegroundColor Cyan
        if ($currentVersion -ne $baseVersion) {
            Write-Host "  [5] Retry local -> v$currentVersion" -ForegroundColor Magenta
        }
        Write-Host ""
        $choice = Read-Host "Choice"

        switch ($choice) {
            "1" { $Version = $patchVer }
            "2" { $Version = $minorVer }
            "3" { $Version = $majorVer }
            "4" { $Version = Read-Host "Enter version (e.g. 1.0.0)" }
            "5" { $Version = $currentVersion }
            default { throw "Invalid choice '$choice'" }
        }
    }

    $cleanVersion = $Version.TrimStart("v")
    if ($cleanVersion -notmatch '^\d+\.\d+\.\d+$') {
        throw "Invalid semantic version '$cleanVersion'. Expected X.Y.Z"
    }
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
    Write-Host "[1/4] Syncing local repo and bumping version to $tag..." -ForegroundColor Cyan
    $ErrorActionPreference = "Continue"
    git pull --rebase origin main 2>&1 | Out-Null
    $ErrorActionPreference = $prevPref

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
    $ErrorActionPreference = "Continue"
    git diff --cached --quiet
    $hasChanges = ($LASTEXITCODE -ne 0)
    $ErrorActionPreference = $prevPref

    if ($hasChanges) {
        git commit -m "chore(release): bump version to $tag"
        if ($LASTEXITCODE -ne 0) { throw "git commit failed (exit code $LASTEXITCODE)" }
    } else {
        Write-Host "  Version already at $cleanVersion; skipping empty commit." -ForegroundColor DarkGray
    }

    $tagMsg = if ($Notes) { $Notes } else { "Release $tag" }
    git tag -f -a $tag -m $tagMsg
    if ($LASTEXITCODE -ne 0) { throw "git tag failed (exit code $LASTEXITCODE)" }

    Write-Host "[3/4] Pushing main and $tag to origin..." -ForegroundColor Cyan
    git push origin main
    if ($LASTEXITCODE -ne 0) { throw "git push origin main failed (exit code $LASTEXITCODE)" }
    git push -f origin $tag
    if ($LASTEXITCODE -ne 0) { throw "git push origin $tag failed (exit code $LASTEXITCODE)" }

    Write-Host "[4/4] Watching GitHub Actions Release Build for $tag..." -ForegroundColor Cyan
    $ErrorActionPreference = "Continue"
    $runId = $null
    for ($i = 0; $i -lt 20; $i++) {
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
            Write-Host "Release $tag published successfully!" -ForegroundColor Green
            Write-Host "Installer: https://github.com/Tijil-Das/Recbird/releases/latest/download/Recbird-setup.exe" -ForegroundColor Gray
        } else {
            Write-Host ""
            Write-Host "[ERROR] GitHub Actions build failed (exit code $watchExit)." -ForegroundColor Red
            Write-Host "--- Failed step logs ---" -ForegroundColor Yellow
            gh run view $runId --log-failed
            Write-Host ""
            $cleanup = Read-Host "Delete failed tag $tag so you can retry cleanly? (Y/n)"
            if ($cleanup -ne "n" -and $cleanup -ne "N") {
                git tag -d $tag 2>$null
                git push origin ":refs/tags/$tag" 2>$null
                Write-Host "Cleaned up tag $tag." -ForegroundColor Yellow
            }
        }
    } else {
        $ErrorActionPreference = $prevPref
        Write-Host "Could not locate workflow run automatically. Check: https://github.com/Tijil-Das/Recbird/actions" -ForegroundColor Yellow
    }
} catch {
    Write-Host ""
    Write-Host "[ERROR] $_" -ForegroundColor Red
} finally {
    Write-Host ""
    Read-Host "Press Enter to exit"
}
