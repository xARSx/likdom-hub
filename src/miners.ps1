$ErrorActionPreference='SilentlyContinue'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$names='xmrig','nbminer','t-rex','lolminer','gminer','phoenixminer','ethminer','cgminer','bfgminer','cpuminer','minerd','nicehash','excavator','nanominer','srbminer','bzminer','rigel','teamredminer','wildrig','claymore','kryptex','ccminer','ewbf','bminer','z-enemy','nheqminer','xmr-stak','trexminer','onezerominer','dynexsolve'
$cmdpat='stratum\+tcp|stratum\+ssl|--donate-level|randomx|\brx/0\b|kawpow|ethash|autolykos|--coin[ =]+monero|-o\s+pool\.'
$sysn='svchost.exe','csrss.exe','lsass.exe','smss.exe','wininit.exe','services.exe','conhost.exe','dwm.exe','explorer.exe'
$safe='avp.exe','avpui.exe','kpm.exe'
$win=([string]$env:SystemRoot).ToLower()
# Windows sometimes returns paths as \\?\C:\... or \??\C:\...; drop that prefix before comparing.
function Get-RealPath([string]$p){ ($p -replace '^\\\\\?\\|^\\\?\?\\','').ToLower() }
# A system process name (svchost.exe...) running from outside the Windows folders = masquerade.
function Test-Masq([string]$path,[string]$ln){
 $lp=Get-RealPath $path
 if(-not ($sysn -contains $ln) -or -not $lp){ return $false }
 -not ($lp.StartsWith($win+'\system32\') -or $lp.StartsWith($win+'\syswow64\') -or $lp -eq ($win+'\'+$ln) -or $lp.StartsWith($win+'\winsxs\')) }
# --- scan (tests cut the script here)
$cores=[Environment]::ProcessorCount
$perf=@{}; Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | % { $perf[[int]$_.IDProcess]=[double]$_.PercentProcessorTime/$cores }
$vis=@{}; Get-Process | ? { $_.MainWindowHandle -ne 0 } | % { $vis[[int]$_.Id]=1 }
$procs=@(Get-CimInstance Win32_Process)
$f=@()
foreach($p in $procs){
 $n=[string]$p.Name; $ln=$n.ToLower(); $base=$ln -replace '\.exe$',''; $path=[string]$p.ExecutablePath; $lp=Get-RealPath $path; $cmd=[string]$p.CommandLine; $id=[int]$p.ProcessId
 if($safe -contains $ln -or $id -le 4){ continue }
 $why=@()
 foreach($m in $names){ if($base -eq $m -or $base.StartsWith($m+'-') -or $base.StartsWith($m+'_') -or $base.StartsWith($m+'.')){ $why+=('name:'+$m); break } }
 if(Test-Masq $path $ln){ $why+=('masq:'+$path) }
 if($cmd -and $cmd -match $cmdpat){ $why+=('cmd:'+$matches[0]) }
 $cpu=[double]$perf[$id]
 if($cpu -gt 35 -and -not $vis[$id] -and $lp -match '\\temp\\|\\downloads\\|\\appdata\\roaming\\'){ $why+='hidden_cpu' }
 if($why.Count){ $f+=[ordered]@{name=$n; pid=$id; path=$path; cpu=[math]::Round($cpu,1); ram_mb=[math]::Round([double]$p.WorkingSetSize/1MB,1); reasons=@($why)} } }
[ordered]@{scanned=$procs.Count; cmd_readable=@($procs | ? { $_.CommandLine }).Count; flagged=@($f); at=[DateTimeOffset]::Now.ToUnixTimeMilliseconds()} | ConvertTo-Json -Depth 5 -Compress
