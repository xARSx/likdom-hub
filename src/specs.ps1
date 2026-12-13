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
# ---- v0.5.2: мониторы (EDID из реестра + активные экраны), звук и периферия, плата и BIOS ----
try{ $o.board=[ordered]@{maker=S (Get-CimInstance Win32_BaseBoard | select -First 1).Manufacturer; product=S (Get-CimInstance Win32_BaseBoard | select -First 1).Product; version=S (Get-CimInstance Win32_BaseBoard | select -First 1).Version} }catch{}
try{ $bi=Get-CimInstance Win32_BIOS | select -First 1; $rd=$null; try{ $rd=$bi.ReleaseDate.ToString('yyyy-MM-dd') }catch{}
 $o.bios=[ordered]@{maker=S $bi.Manufacturer; ver=S $bi.SMBIOSBIOSVersion; date=$rd; smbios=("" + $bi.SMBIOSMajorVersion + '.' + $bi.SMBIOSMinorVersion)} }catch{}
# ---- v0.5.2: мониторы ----
try{
 Add-Type -AssemblyName System.Windows.Forms
 if(-not ('LkDisp' -as [type])){ Add-Type @"
using System; using System.Runtime.InteropServices;
public class LkDisp {
 [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
 public struct DEVMODE { [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmDeviceName; public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra; public int dmFields, dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput; public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmFormName; public short dmLogPixels; public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency; public int a,b,c,d,e,f,g,h; }
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool EnumDisplaySettings(string dev, int mode, ref DEVMODE dm);
}
"@ }
 function EdidText($e,$off){ $sb=''; for($i=$off+5;$i -lt $off+18;$i++){ $b=[int]$e[$i]; if($b -eq 10){break}; if($b -ge 32 -and $b -lt 127){ $sb+=[char]$b } }; $sb.Trim() }
 function DecodeEdid($e){ $r=[ordered]@{}
  $w=([int]$e[8] -shl 8) -bor [int]$e[9]; $r.pnp=(-join @([char](64+(($w -shr 10) -band 31)),[char](64+(($w -shr 5) -band 31)),[char](64+($w -band 31))))
  $r.code=('{0:X4}' -f (([int]$e[11] -shl 8) -bor [int]$e[10]))
  $yr=[int]$e[17]; if($yr -gt 0){ $r.year=1990+$yr }; $wk=[int]$e[16]; if($wk -gt 0 -and $wk -le 54){ $r.week=$wk }
  if([int]$e[21] -gt 0 -and [int]$e[22] -gt 0){ $r.w_cm=[int]$e[21]; $r.h_cm=[int]$e[22] }
  $names=@(); $serial=$null
  for($off=54;$off -le 108;$off+=18){ if([int]$e[$off] -eq 0 -and [int]$e[$off+1] -eq 0){ $t=[int]$e[$off+3]; if($t -eq 0xFC){ $r.name=EdidText $e $off } elseif($t -eq 0xFE){ $names+=,(EdidText $e $off) } } }
  if($names.Count){ $r.texts=@($names | ? { $_ }) }
  $r }
 $mons=@()
 $ids=@{}; try{ Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID -ErrorAction Stop | % { $ids[$_.InstanceName.ToUpper()]=$_ } }catch{}
 $bp=@{}; try{ Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorBasicDisplayParams -ErrorAction Stop | % { $bp[$_.InstanceName.ToUpper()]=$_ } }catch{}
 $cp=@(); try{ $cp=@(Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorConnectionParams -ErrorAction Stop) }catch{}
 $pnp=@(Get-PnpDevice -Class Monitor -ErrorAction SilentlyContinue)
 $dpi=$null; try{ $dpi=[int](Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -Name AppliedDPI -ErrorAction Stop).AppliedDPI }catch{}
 if(-not $dpi){ try{ $dpi=[int](Get-ItemProperty 'HKCU:\Control Panel\Desktop' -Name LogPixels -ErrorAction Stop).LogPixels }catch{} }
 if(-not $dpi){ try{ $dm0=Get-CimInstance Win32_DesktopMonitor | select -First 1; if($dm0.PixelsPerXLogicalInch){ $dpi=[int]$dm0.PixelsPerXLogicalInch } }catch{} }
 $screens=@([System.Windows.Forms.Screen]::AllScreens)
 # активные мониторы: устройства PnP со статусом OK
 $act=@($pnp | ? { $_.Status -eq 'OK' })
 if(-not $act.Count){ $act=@($pnp | ? { $iid=$_.InstanceId; $iid -and @($cp | ? { $_.InstanceName -like ($iid + '*') }).Count }) }
 $idx=0
 foreach($m in $act){
  $id=$m.InstanceId; $key=($id.ToUpper() + '_0')
  $hw=($id -split '\\')[1]
  $o1=[ordered]@{pnp_name=S $m.FriendlyName; hw=$hw}
  try{ $e=(Get-ItemProperty -LiteralPath ('HKLM:\SYSTEM\CurrentControlSet\Enum\' + $id + '\Device Parameters') -Name EDID -ErrorAction Stop).EDID
   if($e -and $e.Length -ge 128){ $d=DecodeEdid $e; foreach($k in $d.Keys){ $o1[$k]=$d[$k] } } }catch{}
  if(-not $o1.pnp -and $hw -match '^([A-Z]{3})'){ $o1.pnp=$matches[1] }
  $w=$ids[$key]; if($w){ if(-not $o1.name){ $n=-join ($w.UserFriendlyName | ? { $_ } | % { [char]$_ }); if($n){ $o1.name=S $n } }; if(-not $o1.year -and $w.YearOfManufacture){ $o1.year=[int]$w.YearOfManufacture } }
  $b=$bp[$key]; if($b -and -not $o1.w_cm -and $b.MaxHorizontalImageSize -and $b.MaxVerticalImageSize){ $o1.w_cm=[int]$b.MaxHorizontalImageSize; $o1.h_cm=[int]$b.MaxVerticalImageSize }
  $c=$cp | ? { $_.InstanceName.ToUpper() -eq $key } | select -First 1; if(-not $c -and $cp.Count -eq 1 -and $act.Count -eq 1){ $c=$cp[0] }
  if($c){ $o1.conn=[int64]$c.VideoOutputTechnology }
  # экран Windows: сопоставляем по порядку активных мониторов (для одного монитора — однозначно)
  $scr=$null; if($screens.Count -eq $act.Count){ $scr=$screens[$idx] } elseif($act.Count -eq 1){ $scr=$screens | ? { $_.Primary } | select -First 1 }
  if($scr){ $o1.primary=[bool]$scr.Primary; $o1.dev=$scr.DeviceName; $o1.w=[int]$scr.Bounds.Width; $o1.h=[int]$scr.Bounds.Height; $o1.bpp=[int]$scr.BitsPerPixel
   try{ $dm=New-Object LkDisp+DEVMODE; $dm.dmSize=[Runtime.InteropServices.Marshal]::SizeOf($dm); if([LkDisp]::EnumDisplaySettings($scr.DeviceName,-1,[ref]$dm)){ if($dm.dmPelsWidth){ $o1.w=[int]$dm.dmPelsWidth; $o1.h=[int]$dm.dmPelsHeight }; if($dm.dmDisplayFrequency -gt 1){ $o1.hz=[int]$dm.dmDisplayFrequency }; if($dm.dmBitsPerPel){ $o1.bpp=[int]$dm.dmBitsPerPel }; $o1.orient=[int]$dm.dmDisplayOrientation } }catch{} }
  if($dpi){ $o1.dpi=$dpi }
  $mons+=,$o1; $idx++ }
 $o.monitors=$mons
 $o.screens_n=$screens.Count
}catch{}
# ---- v0.5.2: звук и периферия ----
try{ $o.audio_dev=@(Get-CimInstance Win32_SoundDevice | ? { $_.Status -eq 'OK' -or -not $_.Status } | % { [ordered]@{name=S $_.Name; maker=S $_.Manufacturer} }) }catch{}
try{ $eps=@(); $seen=@{}
 Get-PnpDevice -Class AudioEndpoint -Status OK -ErrorAction Stop | % { $iid=[string]$_.InstanceId; $kind= if($iid -match '\{0\.0\.1\.'){ 'in' } elseif($iid -match '\{0\.0\.0\.'){ 'out' } else { 'other' }
  $k=$kind + '|' + $_.FriendlyName; if(-not $seen[$k]){ $seen[$k]=1; $eps+=,[ordered]@{name=S $_.FriendlyName; kind=$kind} } }
 $o.audio_ep=$eps }catch{}
try{ $o.pointing=@(Get-CimInstance Win32_PointingDevice | % { [ordered]@{name=S $_.Name; maker=S $_.Manufacturer; hw=S $_.HardwareType; iface=[int]$_.DeviceInterface; type=[int]$_.PointingType; buttons=[int]$_.NumberOfButtons; id=S $_.PNPDeviceID} }) }catch{}
try{ $o.keyboard=@(Get-CimInstance Win32_Keyboard | % { [ordered]@{name=S $_.Name; desc=S $_.Description; fkeys=[int]$_.NumberOfFunctionKeys; layout=S $_.Layout; id=S $_.PNPDeviceID} }) }catch{}
try{ $o.camera=@(Get-PnpDevice -Status OK -ErrorAction Stop | ? { $_.Class -eq 'Camera' -or $_.Class -eq 'Image' } | % { [ordered]@{name=S $_.FriendlyName; class=S $_.Class} }) }catch{}
try{ $bt=@(Get-PnpDevice -Class Bluetooth -Status OK -ErrorAction Stop)
 $radio=@($bt | ? { $_.InstanceId -match '^(USB|PCI|UART)\\' } | % { S $_.FriendlyName } | select -Unique)
 $devs=@($bt | ? { $_.InstanceId -match '^BTH(ENUM|LE)\\DEV_' } | % { S $_.FriendlyName } | ? { $_ } | select -Unique)
 $o.bt=[ordered]@{radio=$radio; devices=$devs} }catch{}
$o | ConvertTo-Json -Depth 7 -Compress
