param([string]$Tag)

$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $version = ($metadata.packages | Where-Object { $_.name -eq 'autoclicktool' }).version
    if (-not $version) { throw 'No version in Cargo.toml' }
    if (-not $Tag) { $Tag = "v$version" }
    if ($Tag -ne "v$version") { throw "Tag $Tag does not match Cargo version $version" }

    cargo test --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed' }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }

    $dist = Join-Path $PSScriptRoot 'dist'
    $exe = Join-Path $metadata.target_directory 'release/AutoClickTool.exe'
    $app = New-Item -ItemType Directory -Path (Join-Path $dist "release-$Tag/AutoClickTool") -Force
    Copy-Item -LiteralPath $exe -Destination (Join-Path $app.FullName 'AutoClickTool.exe') -Force
    $zip = Join-Path $dist "AutoClickTool-$Tag.zip"
    Compress-Archive -LiteralPath $app.FullName -DestinationPath $zip -Force
    Get-Item -LiteralPath $exe, $zip | Select-Object FullName, Length
} finally {
    Pop-Location
}
