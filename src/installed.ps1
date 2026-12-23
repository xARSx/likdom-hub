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
# Ярлыки меню «Пуск» (общие и пользователя): программы без записи в реестре, переносные, веб-приложения Chrome/Edge.
# $have: цель → ключ программы; lnk — её ярлык на рабочем столе.
$have=@{}; foreach($k in @($r.Keys)){ if($r[$k].exe){ $have[$r[$k].exe.ToLower()]=$k } }
$sh=New-Object -ComObject WScript.Shell
$sm="$env:ProgramData\Microsoft\Windows\Start Menu\Programs","$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
$skip='\\(Startup|Administrative Tools|Accessibility|Accessories|System Tools|Windows Kits|Windows PowerShell|Visual Studio Tools|Maintenance)\\'
Get-ChildItem -LiteralPath $sm -Recurse -Filter *.lnk | ? { $_.FullName -notmatch $skip } | % {
 $l=$sh.CreateShortcut($_.FullName); $t=[string]$l.TargetPath; $a=[string]$l.Arguments
 $web=($t -match '(_proxy|chrome|msedge)\.exe$') -and ($a -match '--app-id=')
 if(-not $web -and ($t -notmatch '\.exe$' -or $t -match 'unins|uninstall|setup|installer|helper|crashpad' -or -not (Test-Path -LiteralPath $t))){ return }
 if(-not $web -and ($have.ContainsKey($t.ToLower()) -or $t -like "$env:windir\*" -or $t -match 'likdom-hub\.exe$')){ return }
 $n=$_.BaseName.Trim(); $key=$n.ToLower()
 if($n -match 'uninstall|удалить|удаление|readme|help|справка|website|сайт'){ return }
 if($r.ContainsKey($key)){ if(-not $r[$key].exe){ $r[$key].exe=$_.FullName }; if(-not $web){ $have[$t.ToLower()]=$key }; return }
 if(-not $web){ $have[$t.ToLower()]=$key }
 $r[$key]=[ordered]@{name=$n; publisher=''; version=''; location=[IO.Path]::GetDirectoryName($t); exe=$_.FullName; src=$(if($_.FullName -like "$env:APPDATA*"){'user'}else{'machine'})} }
# Ярлыки рабочего стола (свой и общий): программы без установщика — просто папка с .exe или скриптом.
# Ярлык на python/node/cmd… узнаём по цели вместе с аргументами: цель у таких программ общая.
$dt=[Environment]::GetFolderPath('Desktop'),[Environment]::GetFolderPath('CommonDesktopDirectory')
$dt | ? { $_ -and (Test-Path -LiteralPath $_) } | % { Get-ChildItem -LiteralPath $_ -Filter *.lnk } | % {
 $l=$sh.CreateShortcut($_.FullName); $t=[string]$l.TargetPath; $a=([string]$l.Arguments).Trim()
 $web=($t -match '(_proxy|chrome|msedge)\.exe$') -and ($a -match '--app-id=')
 $own=$a -and ($t -match '\\(pythonw?|pyw?|node|javaw?|cmd|powershell|pwsh|wscript|cscript|mshta)\.exe$')
 if(-not $web -and ($t -notmatch '\.(exe|bat|cmd|pyw?|jar)$' -or $t -match 'unins|uninstall|setup|installer|helper|crashpad|likdom-hub\.exe$' -or -not (Test-Path -LiteralPath $t))){ return }
 $id=$(if($own){ "$t|$a" }else{ $t }).ToLower()
 if(-not $web -and $have.ContainsKey($id)){ $r[$have[$id]].lnk=$_.FullName; return }
 if(-not $web -and -not $own -and $t -like "$env:windir\*"){ return }
 $n=$_.BaseName.Trim(); $key=$n.ToLower()
 if($n -match 'uninstall|удалить|удаление|readme|help|справка|website|сайт'){ return }
 if($r.ContainsKey($key)){ if(-not $r[$key].exe){ $r[$key].exe=$_.FullName; $r[$key].desk=$true }; $r[$key].lnk=$_.FullName; return }
 if(-not $web){ $have[$id]=$key }
 $r[$key]=[ordered]@{name=$n; publisher=''; version=''; location=[IO.Path]::GetDirectoryName($t); exe=$_.FullName; src=$(if($_.FullName -like "$env:PUBLIC\*"){'machine'}else{'user'}); desk=$true; lnk=$_.FullName} }
@($r.Values | Sort-Object { $_.name }) | ConvertTo-Json -Depth 3 -Compress
