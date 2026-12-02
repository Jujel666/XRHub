# Збирає release і установщик: dist\hub-setup-<версія>.exe
# Потрібно: Rust, Python 3, Inno Setup 6 (winget install JRSoftware.InnoSetup),
# Windows SDK (makeappx.exe, signtool.exe) — для пакета меню Windows 11.
# Версія — лише в Cargo.toml (поле version); звідти вона йде в exe, пакет, установщик і назву файлу.
#
# Сертифікат підпису пакета (самопідписаний) створюється при першій збірці в %USERPROFILE%\.hub-signing
# (або $env:HUB_SIGN_DIR). Закритий ключ НІКОЛИ не кладемо в репозиторій; якщо його втратити — буде
# новий сертифікат, і користувачам доведеться довірити його знову (переустановити з варіантом Windows 11).
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(.+)"').Matches[0].Groups[1].Value
Write-Host "Хаб $version"

# --- 1. Збірка. У файлах не повинно бути шляхів з цього ПК (ім'я користувача тощо).
# Окрема тека target\dist, щоб не перезбирати звичайну розробницьку збірку.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$env:RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$rustup=rustup --remap-path-prefix=$root=hub"
cargo build --release --workspace --target-dir target\dist
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
Remove-Item Env:RUSTFLAGS
$rel = Join-Path $root "target\dist\release"
$exe = Join-Path $rel "hub.exe"
$dll = Join-Path $rel "hub_shell.dll"
foreach ($f in $exe, $dll) {
    if (Select-String -Path $f -Pattern $env:USERNAME -SimpleMatch -Quiet) { Write-Warning "у $f лишилося ім'я користувача — перевір RUSTFLAGS" }
}

# --- 2. Піктограма (малюється кодом програми) і перелік сторонніх ліцензій
& $exe --export-icon (Join-Path $root "assets\hub.ico")
python (Join-Path $root "tools\third_party.py")
if ($LASTEXITCODE -ne 0) { throw "third_party.py failed" }

# --- 3. Сертифікат підпису (самопідписаний, створюється один раз)
$signDir = if ($env:HUB_SIGN_DIR) { $env:HUB_SIGN_DIR } else { "$env:USERPROFILE\.hub-signing" }
$pfx = Join-Path $signDir "hub-signing.pfx"
$pwdFile = Join-Path $signDir "hub-signing.pwd.xml"   # пароль, зашифрований DPAPI (лише цей користувач Windows)
$subject = "CN=Jujel666 Hub (self-signed)"
if (-not (Test-Path $pfx)) {
    New-Item -ItemType Directory -Force $signDir | Out-Null
    Write-Host "Створюю самопідписаний сертифікат: $subject"
    $cert = New-SelfSignedCertificate -Type Custom -Subject $subject -KeyUsage DigitalSignature `
        -FriendlyName "Hub package signing (self-signed)" -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}") -NotAfter (Get-Date).AddYears(10)
    $bytes = New-Object byte[] 24
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $sec = ConvertTo-SecureString ([Convert]::ToBase64String($bytes)) -AsPlainText -Force
    Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $sec | Out-Null
    $sec | Export-Clixml $pwdFile
    # закритий ключ лишаємо тільки у файлі .pfx
    Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)" -DeleteKey
}
$sec = Import-Clixml $pwdFile
$plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec))
$pfxObj = New-Object Security.Cryptography.X509Certificates.X509Certificate2($pfx, $plain)
$publisher = $pfxObj.Subject

# --- 4. Пакет MSIX для меню Windows 11
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $sdk) { throw "Windows SDK не знайдено (makeappx.exe)" }
$makeappx = $sdk.FullName
$signtool = Join-Path $sdk.DirectoryName "signtool.exe"
$pkgDir = Join-Path $PSScriptRoot "msix-stage"
Remove-Item $pkgDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$pkgDir\Assets" | Out-Null
$v4 = (($version -split '[^0-9]+' | Where-Object { $_ }) + @(0, 0, 0, 0))[0..2] -join '.'
(Get-Content (Join-Path $PSScriptRoot "msix\AppxManifest.xml") -Raw -Encoding UTF8).
    Replace("@VERSION@", "$v4.0").Replace("@PUBLISHER@", [Security.SecurityElement]::Escape($publisher)) |
    Set-Content (Join-Path $pkgDir "AppxManifest.xml") -Encoding UTF8
& $exe --export-png "$pkgDir\Assets\StoreLogo.png" 50
& $exe --export-png "$pkgDir\Assets\Square150x150Logo.png" 150
& $exe --export-png "$pkgDir\Assets\Square44x44Logo.png" 44
Start-Sleep -Milliseconds 300
$msix = Join-Path $PSScriptRoot "hub-shell.msix"
& $makeappx pack /o /nv /d $pkgDir /p $msix | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }
& $signtool sign /q /fd SHA256 /f $pfx /p $plain $msix
if ($LASTEXITCODE -ne 0) { throw "signtool failed" }

# --- 5. Установщик
$stage = Join-Path $PSScriptRoot "stage"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe, $dll, $msix, assets\hub.ico, README.md, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES.txt, PRIVACY.md, CHANGELOG.md $stage
# відкрита частина сертифіката — її установщик додає в «Довірені особи», якщо користувач вибере меню Windows 11
[IO.File]::WriteAllBytes((Join-Path $stage "hub-signing.cer"), $pfxObj.Export([Security.Cryptography.X509Certificates.X509ContentType]::Cert))

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
          "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 не знайдено (winget install JRSoftware.InnoSetup)" }
& $iscc /Q "/DAppVersion=$version" "/DCertThumb=$($pfxObj.Thumbprint)" (Join-Path $PSScriptRoot "hub.iss")
if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
Get-Item (Join-Path $root "dist\hub-setup-$version.exe")
