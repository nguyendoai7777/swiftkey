param(
    [Alias('f')] [switch] $Force,
    [switch] $Draft
)
$ErrorActionPreference = 'Stop'
if ($IsWindows) {
    Write-Error 'swiftkey là bộ gõ cho Linux Wayland, chỉ đóng gói trên Linux (bash build.sh --project swiftkey).'
    exit 1
}
$forward = @()
if ($Force) { $forward += '-f' }
if ($Draft) { $forward += '--draft' }
& bash (Join-Path $PSScriptRoot 'build.sh') @forward
exit $LASTEXITCODE
