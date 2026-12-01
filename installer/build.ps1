# Збирає release і установщик: dist\hub-setup-<версія>.exe
# Потрібно: Rust, Python 3, Inno Setup 6 (winget install JRSoftware.InnoSetup).
# Версія — лише в Cargo.toml (поле version); звідти вона йде в exe, установщик і назву файлу.
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(.+)"').Matches[0].Groups[1].Value
Write-Host "Хаб $version"

# У exe не повинно бути шляхів з цього ПК (ім'я користувача тощо): підміняємо їх у налагоджувальних рядках.
# Окрема тека target\dist, щоб не перезбирати звичайну розробницьку збірку.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$env:RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$rustup=rustup --remap-path-prefix=$root=hub"
cargo build --release --target-dir target\dist
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
Remove-Item Env:RUSTFLAGS
$exe = Join-Path $root "target\dist\release\hub.exe"
if (Select-String -Path $exe -Pattern ([regex]::Escape($env:USERNAME)) -SimpleMatch -Quiet) {
    Write-Warning "у hub.exe лишилося ім'я користувача — перевір RUSTFLAGS"
}

# піктограма (малюється кодом програми) і перелік сторонніх ліцензій
& $exe --export-icon (Join-Path $root "assets\hub.ico")
python (Join-Path $root "tools\third_party.py")
if ($LASTEXITCODE -ne 0) { throw "third_party.py failed" }

$stage = Join-Path $PSScriptRoot "stage"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe, assets\hub.ico, README.md, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES.txt, PRIVACY.md, CHANGELOG.md $stage

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
          "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 не знайдено (winget install JRSoftware.InnoSetup)" }
& $iscc /Q "/DAppVersion=$version" (Join-Path $PSScriptRoot "hub.iss")
if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
Get-Item (Join-Path $root "dist\hub-setup-$version.exe")
