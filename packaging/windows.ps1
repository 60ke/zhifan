# Run from Developer PowerShell for Visual Studio (x64).
$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "..")
try {
    Get-Command rc.exe -ErrorAction Stop | Out-Null
    if (!$env:GPUI_FXC_PATH) {
        $env:GPUI_FXC_PATH = (Get-Command fxc.exe -ErrorAction Stop).Source
    }
    if (!(Test-Path -LiteralPath $env:GPUI_FXC_PATH -PathType Leaf)) {
        throw "GPUI_FXC_PATH must point to Windows SDK fxc.exe"
    }
    cargo build --locked --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed" }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
    $exe = Join-Path $target "x86_64-pc-windows-msvc/release/zhifan.exe"
    $zip = Join-Path $target "zhifan-windows-x64.zip"
    Compress-Archive -LiteralPath $exe, "README.md", "LICENSE" -DestinationPath $zip -Force
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "Cannot read Cargo metadata" }
    $version = ($metadata.packages | Where-Object { $_.name -eq "zhifan" }).version
    $check = New-Item -ItemType Directory -Path (Join-Path $target ([guid]::NewGuid().ToString()))
    try {
        Expand-Archive -LiteralPath $zip -DestinationPath $check.FullName
        $actual = & (Join-Path $check.FullName "zhifan.exe") --version
        if ($LASTEXITCODE -ne 0 -or $actual -cne "zhifan $version") {
            throw "Package version mismatch"
        }
        & (Join-Path $check.FullName "zhifan.exe") --self-test
        if ($LASTEXITCODE -ne 0) { throw "Package self-test failed" }
        if ($env:ZHIFAN_NATIVE_REVISION) {
            $build = & (Join-Path $check.FullName "zhifan.exe") --build-info
            $revision = $env:ZHIFAN_NATIVE_REVISION.Substring(0, 12)
            if ($LASTEXITCODE -ne 0 -or $build -cne "zhifan $version (git $revision)") {
                throw "Wrong commit"
            }
        }
    } finally {
        Remove-Item -LiteralPath $check.FullName -Recurse -Force
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $zip)" | Tee-Object -Variable checksum
    $checksum | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
} finally {
    Pop-Location
}
