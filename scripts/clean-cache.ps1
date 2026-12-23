param(
    [switch]$KeepDebug
)

$ErrorActionPreference = "SilentlyContinue"
$repoRoot = Split-Path -Parent $PSScriptRoot
$targetDir = Join-Path $repoRoot "target"

if (-not (Test-Path $targetDir)) {
    Write-Host "No target directory found."
    exit 0
}

if (-not $KeepDebug) {
    $debugDir = Join-Path $targetDir "debug"
    if (Test-Path $debugDir) {
        Remove-Item -Path $debugDir -Recurse -Force
        Write-Host "Removed target/debug"
    }
}

$releaseDir = Join-Path $targetDir "release"
if (Test-Path $releaseDir) {
    foreach ($sub in @("build", "incremental")) {
        $p = Join-Path $releaseDir $sub
        if (Test-Path $p) {
            Remove-Item -Path $p -Recurse -Force
            Write-Host "Removed target/release/$sub"
        }
    }

    Get-ChildItem -Path $releaseDir -Filter "*.pdb" -File | Remove-Item -Force

    $nsisDir = Join-Path $releaseDir "bundle\nsis"
    if (Test-Path $nsisDir) {
        $installers = Get-ChildItem -Path $nsisDir -Filter "*.exe" -File | Sort-Object LastWriteTime -Descending
        if ($installers.Count -gt 1) {
            $installers | Select-Object -Skip 1 | ForEach-Object {
                Remove-Item -Path $_.FullName -Force
                Write-Host "Removed old installer: $($_.Name)"
            }
        }
    }
}

Get-ChildItem -Path $repoRoot -Filter "*.log" -File | Remove-Item -Force
Write-Host "Cache cleanup complete."
