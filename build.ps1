# Build bản Windows của Swiftkey, ra <gốc>/release/swiftkey/. Gốc workspace gọi sang đây (`pwsh ./build.ps1 -Project swiftkey`); chạy thẳng cũng được:
#   pwsh swiftkey/build.ps1 [-f]                         # -Force: biên dịch lại mã của ta, giữ thư viện đã build
#   pwsh swiftkey/build.ps1 -Package setup,portable      # không hỏi dạng đóng gói
#   pwsh swiftkey/build.ps1 -Draft                       # thiếu cargo-about vẫn ra bản thử `_draft`
# Hỏi dạng đóng gói (ô tích): bản cài `swiftkey_<version>_win_x64_setup.exe` (tích sẵn; cài theo người dùng, không cần admin) và / hoặc
# bản chạy thẳng `swiftkey_<version>_win_x64_portable.zip`; mỗi tệp kèm `.sha256`. Chỉ x64. Linux / macOS chuyển sang build.sh.
param(
    [Alias('f')] [switch] $Force,
    [string[]] $Package,
    [switch] $Draft
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$repo = $PSScriptRoot
$root = $repo
while (-not (Test-Path (Join-Path $root 'tools/script-lib.ps1'))) {
    $root = Split-Path $root
    if (-not $root) { throw "Không thấy gốc workspace xdesktop (tools/script-lib.ps1) phía trên $repo" }
}
. (Join-Path $root 'tools/script-lib.ps1')

if (-not $IsWindows) {
    if ($Package) { throw '-Package chỉ có trên Windows.' }
    bash (Join-Path $repo 'build.sh') @(if ($Force) { '--force' }) @(if ($Draft) { '--draft' })
    exit $LASTEXITCODE
}
# `-Package setup,portable` từ dòng lệnh đến dạng một chuỗi.
$Package = @($Package | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if (-not $Package) {
    $Package = Select-Many 'Dạng đóng gói:' @(
        (Option 'setup' 'Bản cài (_setup.exe)'), (Option 'portable' 'Bản chạy thẳng (_portable.zip)')) @('setup')
}
foreach ($p in $Package) { if ($p -notin 'setup', 'portable') { throw "-Package: setup, portable (không phải '$p')" } }

# Master build ở swiftkey/target/release-build (như build.sh); worktree <repo>-w<N> ở swiftkey/target/w<N> (D-18).
if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $root 'swiftkey/target/release-build'
    if ((Resolve-Path $repo).Path -ne (Resolve-Path (Join-Path $root 'swiftkey')).Path) {
        $env:CARGO_TARGET_DIR = Join-Path $root "swiftkey/target/$((Split-Path $repo -Leaf) -replace '^swiftkey-', '')"
    }
}
if ($Force) {
    cargo clean --release --target x86_64-pc-windows-msvc --manifest-path (Join-Path $repo 'Cargo.toml') -p swiftkey-core -p swiftkey-daemon -p swiftkey-ui -p materiant -p devtool
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
& (Join-Path $repo 'packaging/windows/build-installer.ps1') -OutDir (Join-Path $root 'release/swiftkey') -Package $Package -Draft:$Draft
exit $LASTEXITCODE
