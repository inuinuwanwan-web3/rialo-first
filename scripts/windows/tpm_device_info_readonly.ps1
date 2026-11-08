# Single read-only Tbsi_GetDeviceInfo probe. No NV/key/context/service-control APIs.
$ErrorActionPreference='Stop';$ProgressPreference='SilentlyContinue'
[Console]::OutputEncoding=New-Object Text.UTF8Encoding($false)
$r=[ordered]@{
 helper_schema='1.0';scope='READ_ONLY_TBS_DEVICE_INFO';
 observed_at_utc=[DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ');
 token_elevated=$false;status='unknown';reason='probe_unavailable';
 api_call_attempts=0;api_return_code=$null;api_return_hex=$null;input_size_bytes=16;input_struct_version=2;
 device_info=$null;tpm_ready='UNKNOWN';nv_counter_support='UNKNOWN';
 production_use_allowed=$false;independent_anchor_verified=$false
}
try {
 $r.token_elevated=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
 if($r.token_elevated){$r.status='rejected';$r.reason='elevated_token_rejected'}
 else {
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class ReadOnlyTbsDeviceInfo {
 [StructLayout(LayoutKind.Sequential, Pack=4)]
 public struct Info {
  public UInt32 structVersion;
  public UInt32 tpmVersion;
  public UInt32 tpmInterfaceType;
  public UInt32 tpmImpRevision;
 }
 [DllImport("tbs.dll", ExactSpelling=true, CallingConvention=CallingConvention.Winapi)]
 [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
 private static extern UInt32 Tbsi_GetDeviceInfo(UInt32 size, ref Info info);
 private static int attempted=0;
 public static UInt32 ReadOnce(out Info info) {
  if(Interlocked.CompareExchange(ref attempted,1,0)!=0) throw new InvalidOperationException("single_call_only");
  info=new Info();info.structVersion=2;
  if(Marshal.SizeOf(typeof(Info))!=16) throw new InvalidOperationException("invalid_abi_size");
  return Tbsi_GetDeviceInfo(16,ref info);
 }
}
'@
  $info=New-Object ReadOnlyTbsDeviceInfo+Info
  $r.api_call_attempts=1
  [uint32]$code=[ReadOnlyTbsDeviceInfo]::ReadOnce([ref]$info)
  $r.api_return_code=$code;$r.api_return_hex=('0x{0:X8}' -f $code)
  if($code -eq 0){
   $r.device_info=[ordered]@{structVersion=$info.structVersion;tpmVersion=$info.tpmVersion;tpmInterfaceType=$info.tpmInterfaceType;tpmImpRevision=$info.tpmImpRevision}
   $r.status='observed';$r.reason='device_info_received'
  }else{$r.status='rejected';$r.reason='tbs_api_error'}
 }
}catch [UnauthorizedAccessException] {$r.status='rejected';$r.reason='permission_denied'}
catch {$r.status='unknown';$r.reason='probe_unavailable'}
[Console]::WriteLine(($r|ConvertTo-Json -Depth 4 -Compress))
if($r.status -eq 'rejected'){exit 2}
