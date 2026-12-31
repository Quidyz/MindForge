$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path $PSScriptRoot)
$root = (Get-Location).Path
$target = Join-Path $root 'target'
$folder = 'staged-' + [guid]::NewGuid().ToString('N')
$snapshot = Join-Path $target $folder
New-Item -ItemType Directory -Path $snapshot | Out-Null
try {
    # Use the index even for partial commits. Inherit the local Cargo linker config.
    git checkout-index --all --prefix="target/$folder/"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $env:CARGO_TARGET_DIR = Join-Path $target 'pre-commit'
    Push-Location -LiteralPath $snapshot
    try {
        Write-Host '[1/4] Rustfmt'
        cargo +stable fmt --check
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
        Write-Host '[2/4] Tests'
        cargo +stable test --locked
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
        Write-Host '[3/4] Clippy'
        cargo +stable clippy --locked --all-targets -- -D warnings
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
        Write-Host '[4/4] Release'
        cargo +stable build --release --locked
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    } finally { Pop-Location }
} finally {
    $resolved = (Resolve-Path -LiteralPath $snapshot).Path
    if ($resolved -eq $snapshot -and (Split-Path $resolved) -eq $target) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
