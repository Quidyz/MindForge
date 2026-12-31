$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $triple = 'x86_64-pc-windows-msvc'
    $version = (Get-Content Cargo.toml | Select-String '^version = "([^"]+)"').Matches.Groups[1].Value
    $name = "MindForge-$version-windows-x64"
    # Apply static CRT linkage to target crates, not host proc macros.
    cargo --config 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=+crt-static"]' build --release --locked --target $triple
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
    $exe = "target/$triple/release/mindforge.exe"
    $archive = "target/$name.zip"
    Compress-Archive -LiteralPath $exe -DestinationPath $archive -Force
    $hash = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name.zip" | Set-Content "$archive.sha256" -Encoding ascii
    Write-Output "$archive  SHA256: $hash"
} finally {
    Pop-Location
}
