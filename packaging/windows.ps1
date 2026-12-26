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
    Get-FileHash -Algorithm SHA256 $zip
} finally {
    Pop-Location
}
