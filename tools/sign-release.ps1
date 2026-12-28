# Release signing with the maintainer's own ECDSA P-256 key (built-in Windows crypto, no extra tools).
# ASCII only: Windows PowerShell 5.1 misreads UTF-8 without BOM.
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\sign-release.ps1 -NewKey             - create the key (once)
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\sign-release.ps1 path\likdom-hub.exe - write likdom-hub.exe.sig
# The private key stays outside the repo: %USERPROFILE%\.likdom-hub-signing\release-key.private. Never commit or publish it.
# The public key (hex) is built into src/sign.rs; the app checks every update against it.
param([string]$File, [switch]$NewKey)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core
$dir = Join-Path $env:USERPROFILE '.likdom-hub-signing'
$priv = Join-Path $dir 'release-key.private'
$hex = { param($b) -join ($b | ForEach-Object { $_.ToString('x2') }) }

if ($NewKey) {
    if (Test-Path $priv) { throw "Key already exists: $priv (released versions trust only this key)." }
    New-Item -ItemType Directory -Force $dir | Out-Null
    $p = New-Object Security.Cryptography.CngKeyCreationParameters
    $p.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $k = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $null, $p)
    [IO.File]::WriteAllBytes($priv, $k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob))
    "Public key for src/sign.rs:"
    & $hex $k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
    return
}

if (-not $File) { throw 'Pass a file to sign, or -NewKey.' }
$path = (Resolve-Path $File).Path
$bytes = [IO.File]::ReadAllBytes($path)
# Never sign a file that needs the Visual C++ runtime or carries the builder's paths (ASCII and UTF-16 at both offsets).
$text = [Text.Encoding]::ASCII.GetString($bytes) + [Text.Encoding]::Unicode.GetString($bytes) + [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
foreach ($bad in 'VCRUNTIME140', 'MSVCP140', 'C:\Users\', $env:USERNAME) {
    if ($text.IndexOf($bad, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "Not signed: '$bad' found in $path. Build with +crt-static and --remap-path-prefix." }
}
$k = [Security.Cryptography.CngKey]::Import([IO.File]::ReadAllBytes($priv), [Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob)
$ec = New-Object Security.Cryptography.ECDsaCng $k
$sha = [Security.Cryptography.SHA256]::Create().ComputeHash($bytes)
$sig = & $hex $ec.SignHash($sha)   # 64 bytes r||s, the format BCryptVerifySignature expects
[IO.File]::WriteAllText("$path.sig", $sig, (New-Object Text.UTF8Encoding $false))
"Signature: $path.sig"
"Public key: $(& $hex $k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob))"
