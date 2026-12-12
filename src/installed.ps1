$ErrorActionPreference='SilentlyContinue'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$keys='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*','HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
$r=@{}
foreach($k in $keys){ Get-ItemProperty $k | ? { $_.DisplayName -and -not $_.SystemComponent -and -not $_.ParentKeyName -and ([string]$_.ReleaseType) -notmatch 'Update|Hotfix' } | % {
 $exe=$null; $di=[string]$_.DisplayIcon
 if($di){ $c=($di -split ',')[0].Trim('"',' '); if($c -match '\.exe$' -and $c -notmatch 'unins|uninstall|setup|installer' -and (Test-Path -LiteralPath $c)){ $exe=$c } }
 $n=([string]$_.DisplayName).Trim(); $key=$n.ToLower()
 if(-not $r.ContainsKey($key)){ $r[$key]=[ordered]@{name=$n; publisher=([string]$_.Publisher).Trim(); version=[string]$_.DisplayVersion; location=([string]$_.InstallLocation).Trim('"',' '); exe=$exe; src=$(if($k -like 'HKCU*'){'user'}else{'machine'})} }
 elseif(-not $r[$key].exe -and $exe){ $r[$key].exe=$exe } } }
Get-AppxPackage | ? { -not $_.IsFramework -and $_.SignatureKind -ne 'System' -and -not $_.NonRemovable } | % {
 $m=$null; $app=$null; try{ $m=Get-AppxPackageManifest $_ }catch{}
 $dn=$null; if($m){ $dn=[string]$m.Package.Properties.DisplayName; $app=@($m.Package.Applications.Application)[0] }
 if(-not $dn -or $dn -like 'ms-resource*'){ $dn=[string]$_.Name }
 if(-not $app){ return }
 $key=$dn.ToLower()
 if(-not $r.ContainsKey($key)){ $r[$key]=[ordered]@{name=$dn; publisher=($_.Publisher -replace '^CN=([^,]+).*','$1'); version=[string]$_.Version; location=[string]$_.InstallLocation; exe=$null; src='store'} } }
@($r.Values | Sort-Object { $_.name }) | ConvertTo-Json -Depth 3 -Compress
