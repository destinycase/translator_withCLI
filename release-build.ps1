# 배포용 릴리스 빌드: exe 안에 이 PC의 경로(사용자 폴더, 프로젝트 폴더)가 남지 않게 지운다.
# 사용: powershell -NoProfile -File release-build.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
# 뒤에 적은 규칙이 먼저 맞는다(더 구체적인 경로를 뒤에)
$env:RUSTFLAGS = @(
    "--remap-path-prefix=$env:USERPROFILE=~",
    "--remap-path-prefix=$rustupHome=rustup",
    "--remap-path-prefix=$cargoHome\registry\src=crates",
    "--remap-path-prefix=$PSScriptRoot=."
) -join ' '
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
# 확인: 사용자 이름·사용자 폴더·프로젝트 폴더가 exe에 없어야 한다
# CARGO_TARGET_DIR을 주면 그 폴더에 만든다(번역기가 켜져 있어 target의 exe를 바꿀 수 없을 때)
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }
$bytes = [IO.File]::ReadAllBytes((Join-Path $target 'release\cli-translator.exe'))
$text = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
$bad = @($env:USERNAME, $env:USERPROFILE, $PSScriptRoot, $env:COMPUTERNAME) | Where-Object { $_ -and $text.IndexOf($_, [StringComparison]::OrdinalIgnoreCase) -ge 0 }
if ($bad) { Write-Error "exe에 이 PC의 정보가 남아 있습니다 ($($bad.Count)건)"; exit 1 }
Write-Host "exe에 이 PC의 경로·이름 없음"
