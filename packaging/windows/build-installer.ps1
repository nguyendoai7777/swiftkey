<#
.SYNOPSIS
  Dựng bản Windows của Swiftkey (bê `pix/packaging/windows`): build release → trang giấy phép (`cargo deny` đỏ thì dừng) → bản cài NSIS
  `<OutDir>/swiftkey_<version>_win_x64_setup.exe` và / hoặc bản chạy thẳng `swiftkey_<version>_win_x64_portable.zip`, mỗi tệp kèm
  `.sha256`. Bước nào đỏ thì dừng. Không ký mã: SmartScreen sẽ cảnh báo (ký là dịch vụ trả phí, chủ dự án quyết).

.EXAMPLE
  winget install NSIS.NSIS; cargo install cargo-deny --locked; cargo install cargo-about --locked --features cli
  pwsh packaging/windows/build-installer.ps1
  pwsh packaging/windows/build-installer.ps1 -OutDir ../release/swiftkey -Package setup,portable
#>
param(
    [string] $OutDir,
    [string] $Makensis,
    [ValidateSet('setup', 'portable')] [string[]] $Package = @('setup'),
    [switch] $SkipBuild,
    # Thiếu `cargo about` thì vẫn ra bản thử (không có trang giấy phép), tên có `_draft`; không dùng để phát hành.
    [switch] $Draft
)
$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
if (-not $OutDir) { $OutDir = Join-Path $repo 'dist' }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$stage = Join-Path $OutDir 'swiftkey-stage'
$triple = 'x86_64-pc-windows-msvc'

function Find-Makensis {
    if ($Makensis) { return (Resolve-Path $Makensis).Path }
    $onPath = Get-Command makensis -ErrorAction Ignore
    if ($onPath) { return $onPath.Source }
    # Worktree nằm ở `.claude/worktrees/…`: tìm theo checkout chính của repo (`<…>/swiftkey/.git`), không theo thư mục đang đứng.
    $main = git -C $repo rev-parse --path-format=absolute --git-common-dir 2>$null
    # NSIS portable: trong `<gốc workspace>/tools/nsis` hoặc cạnh gốc workspace (`xdesktop/../tools/nsis` — chỗ fastcast và groove tìm).
    $known = @(
        (Join-Path $repo '../tools/nsis/makensis.exe'),
        (Join-Path $repo '../../tools/nsis/makensis.exe'),
        $(if ($main) { Join-Path $main '../../tools/nsis/makensis.exe' }),
        $(if ($main) { Join-Path $main '../../../tools/nsis/makensis.exe' }),
        (Join-Path ${env:ProgramFiles(x86)} 'NSIS/makensis.exe'),
        (Join-Path $env:ProgramFiles 'NSIS/makensis.exe')
    )
    foreach ($path in ($known | Where-Object { $_ })) { if (Test-Path -LiteralPath $path) { return (Resolve-Path $path).Path } }
    throw 'makensis not found: winget install NSIS.NSIS, or pass -Makensis <path>'
}
$nsis = if ('setup' -in $Package) { Find-Makensis }

$metadata = cargo metadata --format-version 1 --no-deps --manifest-path (Join-Path $repo 'Cargo.toml') | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
$version = ($metadata.packages | Where-Object name -EQ 'swiftkey-daemon').version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "version $version does not fit VIProductVersion" }
$release = Join-Path $metadata.target_directory "$triple/release"

if (-not $SkipBuild) {
    # Hết chỗ giữa chừng thì cargo báo `os error 112` ở một tệp rlib / rmeta bất kỳ — câu lỗi không nói việc cần làm và để lại
    # build dở. Soát trước: release + thư mục tạm của linker + stage NSIS cần cỡ chục GB. Dọn: `pwsh ./clean.ps1 -All`.
    $targetRoot = [IO.Path]::GetFullPath($(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { $repo }))
    $volume = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($targetRoot))
    if ($volume.AvailableFreeSpace -lt 10GB) {
        throw ('ổ {0} chỉ còn {1:N1} GB — cần ≥ 10 GB để build release (dọn bản build cũ: pwsh ./clean.ps1 -All)' -f
            $volume.Name, ($volume.AvailableFreeSpace / 1GB))
    }
    Push-Location $repo
    try {
        cargo build --release --locked --target $triple -p swiftkey-daemon -p swiftkey-ui --bins
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
}
foreach ($exe in 'swiftkey.exe', 'swiftkey-ui.exe') {
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes((Join-Path $release $exe)))
    # Inspector (D-19) chỉ có ở bản debug: bản cài mà còn chuỗi của nó thì build sai profile.
    if ('inspector-pick', 'Hover to highlight' | Where-Object { $text.Contains($_) }) { throw "$exe còn inspector (bản debug?)" }
}

function Write-Sha([string] $File) {
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
    Set-Content -Encoding ascii -LiteralPath "$File.sha256" -Value "$sha  $(Split-Path -Leaf $File)"
    Write-Host ("{0}: {1:N1} MB, sha256 {2}" -f $File, ((Get-Item -LiteralPath $File).Length / 1MB), $sha)
}

if (Test-Path -LiteralPath $stage) { Remove-Item -Recurse -Force -LiteralPath $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
try {
    foreach ($exe in 'swiftkey.exe', 'swiftkey-ui.exe') { Copy-Item -LiteralPath (Join-Path $release $exe) -Destination $stage }
    Copy-Item -LiteralPath (Join-Path $repo 'packaging/windows/swiftkey.ico') -Destination $stage
    $draftBuild = $false
    if ($Draft -and -not (Get-Command cargo-about -ErrorAction Ignore)) {
        Write-Warning 'Thiếu cargo-about: bản _draft, không có trang giấy phép bên thứ ba.'
        $draftBuild = $true
        New-Item -ItemType Directory -Force (Join-Path $stage 'licenses') | Out-Null
        Set-Content -Encoding utf8 -LiteralPath (Join-Path $stage 'licenses/README.txt') -Value 'Draft build: third-party license page not generated.'
    } else {
        node (Join-Path $repo 'packaging/licenses/gen-licenses.mjs') (Join-Path $stage 'licenses')
        if ($LASTEXITCODE -ne 0) { throw "gen-licenses failed (exit $LASTEXITCODE)" }
    }

    # Tên tệp: {app}_{version}_{os}_{arch}_{setup.exe | portable.zip}
    $base = Join-Path $OutDir "swiftkey_${version}_win_x64$(if ($draftBuild) { '_draft' })"
    if ('setup' -in $Package) {
        $setup = "${base}_setup.exe"
        & $nsis /V2 /WX /INPUTCHARSET UTF8 `
            "/DVERSION=$version" "/DVERSION4=$version.0" "/DSTAGE=$stage" `
            "/DICON=$(Join-Path $repo 'packaging/windows/swiftkey.ico')" "/DOUTFILE=$setup" `
            (Join-Path $repo 'packaging/windows/swiftkey.nsi')
        if ($LASTEXITCODE -ne 0) { throw "makensis failed (exit $LASTEXITCODE)" }
        Write-Sha $setup
    }
    if ('portable' -in $Package) {
        # Giải nén ra một thư mục `swiftkey`, không rải tệp ra chỗ giải nén.
        $zip = "${base}_portable.zip"
        $tree = Join-Path $OutDir 'swiftkey-portable'
        if (Test-Path -LiteralPath $tree) { Remove-Item -Recurse -Force -LiteralPath $tree }
        New-Item -ItemType Directory -Force $tree | Out-Null
        Copy-Item -Recurse -LiteralPath $stage -Destination (Join-Path $tree 'swiftkey')
        Remove-Item -LiteralPath $zip -ErrorAction Ignore
        Compress-Archive -Path (Join-Path $tree 'swiftkey') -DestinationPath $zip -CompressionLevel Optimal
        Remove-Item -Recurse -Force -LiteralPath $tree
        Write-Sha $zip
    }
} finally {
    Remove-Item -Recurse -Force -LiteralPath $stage -ErrorAction SilentlyContinue
}
