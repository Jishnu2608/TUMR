# OPT-146: the recorder of scripts/stress/stress.py. One JSON line about every 2 s: the whole PC (processor, free memory, commit) and, per group of programs, processor (% of the whole PC), private and in-RAM MB, number
param([string]$Out,[int]$Max=900)
Add-Type @"
using System;using System.Runtime.InteropServices;
public class S{[DllImport("kernel32")]public static extern bool GetSystemTimes(out long i,out long k,out long u);
[StructLayout(LayoutKind.Sequential)]public class M{public uint l=64;public uint load;public ulong tp,ap,tc,ac,tv,av,ax;}
[DllImport("kernel32")]public static extern bool GlobalMemoryStatusEx([In,Out]M m);}
"@
$c=[Environment]::ProcessorCount; $kind=@{}; $last=@{}; $t0=Get-Date; $p=$t0; $i0=0L;$k0=0L;$u0=0L; [void][S]::GetSystemTimes([ref]$i0,[ref]$k0,[ref]$u0)
$names='tumr-core','tumr-desktop','tumr','qemu-system-x86_64','qemu-system-x86_64-headless','emulator','java','adb','netsimd','node','dart','dartvm','dartaotruntime','cmd','cl','clang','clang++','ninja','cmake'
Remove-Item "$Out.stop" -ErrorAction SilentlyContinue
while(((Get-Date)-$t0).TotalSeconds -lt $Max -and -not (Test-Path "$Out.stop")){ Start-Sleep -Milliseconds 1700
 $n=Get-Date; $dt=($n-$p).TotalSeconds; $p=$n; $i=0L;$k=0L;$u=0L; [void][S]::GetSystemTimes([ref]$i,[ref]$k,[ref]$u); $tot=($k-$k0)+($u-$u0); $cpu=100*(1-($i-$i0)/[math]::Max(1,$tot)); $i0=$i;$k0=$k;$u0=$u
 $m=New-Object S+M; [void][S]::GlobalMemoryStatusEx($m); $g=@{}
 foreach($q in Get-Process -Name $names -ErrorAction SilentlyContinue){ if(-not $kind.ContainsKey($q.Id)){ $kind[$q.Id]= switch -regex ($q.Name){ '^java'{ $l=(Get-CimInstance Win32_Process -Filter "ProcessId=$($q.Id)").CommandLine; if($l -match 'KotlinCompileDaemon'){'kotlin'}elseif($l -match 'GradleDaemon'){'gradle'}elseif($l -match 'GradleWorker'){'gworker'}else{'gclient'} } '^qemu|^emulator|^netsimd'{'emulator'} '^cl|^ninja|^cmake'{'native'} '^dart'{'dart'} '^tumr-core$'{'core';break} '^tumr$'{'cli';break} '^tumr-desktop'{'window'} default{$q.Name} } }
  $s=0; try{$s=$q.TotalProcessorTime.TotalSeconds}catch{}; $d= if($last.ContainsKey($q.Id)){[math]::Max(0,$s-$last[$q.Id])}else{0}; $last[$q.Id]=$s; $z=$kind[$q.Id]; if(-not $g[$z]){$g[$z]=@(0,0,0,0)}; $g[$z][0]+=$d/$dt/$c*100; $g[$z][1]+=$q.PrivateMemorySize64/1MB; $g[$z][2]+=$q.WorkingSet64/1MB; $g[$z][3]+=1 }
 $o=[ordered]@{t=(Get-Date).ToUniversalTime().Subtract([datetime]'1970-01-01').TotalSeconds;cpu=[math]::Round($cpu,1);free=[int]($m.ap/1MB);commit=[int](($m.tc-$m.ac)/1MB);g=@{}}; foreach($z in $g.Keys){$o.g[$z]=@([math]::Round($g[$z][0],1),[int]$g[$z][1],[int]$g[$z][2],$g[$z][3])}
 ($o|ConvertTo-Json -Compress -Depth 4)|Out-File -Append -Encoding ascii $Out }
