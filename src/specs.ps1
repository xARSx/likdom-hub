$ErrorActionPreference='SilentlyContinue'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
function S($v){ if($null -eq $v){ return $null }; "$v".Trim() }
$o=[ordered]@{}
try{ $cs=Get-CimInstance Win32_ComputerSystem; $csp=Get-CimInstance Win32_ComputerSystemProduct; $os=Get-CimInstance Win32_OperatingSystem
 $o.system=[ordered]@{maker=S $cs.Manufacturer; model=S $cs.Model; product=S $csp.Version; pc_type=[int]$cs.PCSystemType; os=S $os.Caption; os_ver=S $os.Version; arch=S $os.OSArchitecture} }catch{}
try{ $o.cpu=@(Get-CimInstance Win32_Processor | % { [ordered]@{name=S $_.Name; maker=S $_.Manufacturer; cores=[int]$_.NumberOfCores; threads=[int]$_.NumberOfLogicalProcessors; max_mhz=[int]$_.MaxClockSpeed; l2_kb=[int]$_.L2CacheSize; l3_kb=[int]$_.L3CacheSize; socket=S $_.SocketDesignation; virt=[bool]$_.VirtualizationFirmwareEnabled} }) }catch{}
try{ $arr=Get-CimInstance Win32_PhysicalMemoryArray | select -First 1
 $o.ram=[ordered]@{slots=[int]$arr.MemoryDevices; max_kb=[double]$arr.MaxCapacityEx; sticks=@(Get-CimInstance Win32_PhysicalMemory | % { [ordered]@{slot=S $_.DeviceLocator; bank=S $_.BankLabel; bytes=[double]$_.Capacity; speed=[int]$_.Speed; conf_speed=[int]$_.ConfiguredClockSpeed; type=[int]$_.SMBIOSMemoryType; form=[int]$_.FormFactor; maker=S $_.Manufacturer; part=S $_.PartNumber} })} }catch{}
$vram=@{}
try{ Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' | % { try{ $q=$_.'HardwareInformation.qwMemorySize'; if($q -and $_.DriverDesc){ $vram[[string]$_.DriverDesc]=[double]$q } }catch{} } }catch{}
try{ $o.gpu=@(Get-CimInstance Win32_VideoController | % { $dd=$null; try{ $dd=$_.DriverDate.ToString('yyyy-MM-dd') }catch{}; [ordered]@{name=S $_.Name; proc=S $_.VideoProcessor; ram=[double]$_.AdapterRAM; qw=$vram[[string]$_.Name]; driver=S $_.DriverVersion; driver_date=$dd; w=[int]$_.CurrentHorizontalResolution; h=[int]$_.CurrentVerticalResolution; hz=[int]$_.CurrentRefreshRate} }) }catch{}
try{ $ips=@{}; Get-NetIPAddress -AddressFamily IPv4 | % { $ips[[int]$_.InterfaceIndex]=[string]$_.IPAddress }
 $o.net=@(Get-NetAdapter | % { [ordered]@{name=S $_.Name; desc=S $_.InterfaceDescription; status=S $_.Status; speed=[double]$_.ReceiveLinkSpeed; media=S $_.PhysicalMediaType; virtual=[bool]$_.Virtual; hw=[bool]$_.HardwareInterface; ip=$ips[[int]$_.ifIndex]} }) }catch{}
try{ $w=(netsh wlan show interfaces) -join "`n"; if($w -match '(\d+)\s*%'){ $o.wifi_signal=[int]$matches[1] }; if($w -match '802\.11[a-z]+'){ $o.wifi_radio=$matches[0] } }catch{}
try{ $o.disks=@(Get-PhysicalDisk | % { [ordered]@{name=S $_.FriendlyName; media=S $_.MediaType; bus=S $_.BusType; bytes=[double]$_.Size} }) }catch{}
try{ $b=Get-CimInstance Win32_Battery | select -First 1
 if($b){ $pb=Get-CimInstance Win32_PortableBattery | select -First 1
  $bat=[ordered]@{name=S $b.Name; chem_code=[int]$b.Chemistry; maker=S $pb.Manufacturer; design_mwh=[double]$pb.DesignCapacity; design_mv=[double]$pb.DesignVoltage; full_mwh=$null; cycles=$null; chem=$null; win_full_s=$null; win_design_s=$null}
  try{ $bat.full_mwh=[double](Get-CimInstance -Namespace root\wmi BatteryFullChargedCapacity | select -First 1).FullChargedCapacity }catch{}
  try{ $bat.cycles=[int](Get-CimInstance -Namespace root\wmi BatteryCycleCount | select -First 1).CycleCount }catch{}
  try{ $p=Join-Path $env:TEMP ('likdom-bat-'+[guid]::NewGuid().ToString('N')+'.xml'); powercfg /batteryreport /xml /output $p | Out-Null
   [xml]$x=Get-Content -Raw $p; Remove-Item -LiteralPath $p -Force
   $bb=@($x.BatteryReport.Batteries.Battery)[0]
   if($bb){ $bat.chem=S $bb.Chemistry; if(-not $bat.maker){ $bat.maker=S $bb.Manufacturer }; if(-not $bat.design_mwh){ $bat.design_mwh=[double]$bb.DesignCapacity }; if(-not $bat.full_mwh){ $bat.full_mwh=[double]$bb.FullChargeCapacity }; if(-not $bat.cycles){ $bat.cycles=[int]$bb.CycleCount } }
   $re=$x.BatteryReport.RuntimeEstimates
   if($re){ $bat.win_full_s=[Xml.XmlConvert]::ToTimeSpan([string]$re.FullChargeCapacity.ActiveRuntime).TotalSeconds; $bat.win_design_s=[Xml.XmlConvert]::ToTimeSpan([string]$re.DesignCapacity.ActiveRuntime).TotalSeconds } }catch{}
  $o.battery=$bat } }catch{}
try{ $g=(powercfg /getactivescheme) -join ' '; if($g -match '([0-9a-fA-F]{8}-[0-9a-fA-F-]{27})\s*\((.+)\)'){ $o.plan=[ordered]@{guid=$matches[1]; name=$matches[2].Trim()} } }catch{}
try{ $k=Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes'; $o.overlay_ac=S $k.ActiveOverlayAcPowerScheme; $o.overlay_dc=S $k.ActiveOverlayDcPowerScheme }catch{}
try{ $c=(powercfg /q SCHEME_CURRENT SUB_PROCESSOR SYSCOOLPOL) -join "`n"; $m=[regex]::Matches($c,'0x([0-9a-fA-F]{8})'); if($m.Count -ge 2){ $o.cool_ac=[Convert]::ToInt32($m[$m.Count-2].Groups[1].Value,16); $o.cool_dc=[Convert]::ToInt32($m[$m.Count-1].Groups[1].Value,16) } }catch{}
try{ $acpi=$false; try{ $null=Get-CimInstance -Namespace root\wmi MSAcpi_ThermalZoneTemperature -ErrorAction Stop; $acpi=$true }catch{}
 $o.thermal=[ordered]@{zones=@(Get-CimInstance Win32_PerfFormattedData_Counters_ThermalZoneInformation | % { S $_.Name }); fans=@(Get-CimInstance Win32_Fan | % { [ordered]@{name=S $_.Name; active=[bool]$_.ActiveCooling; speed=$_.DesiredSpeed} }); probes=@(Get-CimInstance Win32_TemperatureProbe).Count; acpi=$acpi} }catch{}
$o | ConvertTo-Json -Depth 6 -Compress
