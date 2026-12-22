# Builds the mod on a PC without Visual Studio's C++ tools.
# cargo-horizon asks for the Rust toolchain "1.99.1", which rustup takes to be the MSVC one.
# A rustup home of our own, whose default host is GNU, turns that into the GNU toolchain
# without changing the user's rustup settings.
$ErrorActionPreference = 'Stop'

$name = '1.99.1-x86_64-pc-windows-gnu'
$real = Join-Path $env:USERPROFILE ".rustup\toolchains\$name"
if (-not (Test-Path $real)) {
    throw "Rust toolchain $name is missing. Install it: rustup toolchain install $name --target wasm32-wasip1"
}

# Outside the project: cargo-horizon copies the project and refuses the link.
$rustup = Join-Path $env:USERPROFILE '.rustup-gnu'
$link = Join-Path $rustup "toolchains\$name"
if (-not (Test-Path $link)) {
    New-Item -ItemType Directory -Force (Join-Path $rustup 'toolchains') | Out-Null
    New-Item -ItemType Junction -Path $link -Target $real | Out-Null
}
Set-Content (Join-Path $rustup 'settings.toml') "version = `"12`"`ndefault_host_triple = `"x86_64-pc-windows-gnu`""

$before = $env:RUSTUP_HOME, $env:RUSTUP_TOOLCHAIN
$env:RUSTUP_HOME = $rustup
$env:RUSTUP_TOOLCHAIN = $null
Push-Location $PSScriptRoot
try {
    cargo +1.99.1 horizon-mod build --wasm
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
} finally {
    Pop-Location
    $env:RUSTUP_HOME, $env:RUSTUP_TOOLCHAIN = $before
}
