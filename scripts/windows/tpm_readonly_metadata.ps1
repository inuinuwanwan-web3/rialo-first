# Capability metadata only. No TPM exports are invoked, no service/credential/key operations.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$r = [ordered]@{
    helper_schema='1.0'; scope='READ_ONLY_CAPABILITY_METADATA';
    observed_at_utc=[DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ');
    token_elevated=$false; status='unknown'; reason='metadata_unavailable';
    tpm_recognition='UNKNOWN'; tpm_ready='UNKNOWN'; reset_state='UNKNOWN';
    api_exports=[ordered]@{Tbsi_GetDeviceInfo=$null; NCryptOpenStorageProvider=$null}
}
try {
    $r.token_elevated=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($r.token_elevated) {
        $r.status='rejected'; $r.reason='elevated_token_rejected'
    } else {
        # Parse PE export metadata as data; never load or invoke the TPM/provider DLL.
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Collections.Generic;
public static class ReadOnlyTpmExportMetadata {
    private static ushort U16(byte[] b,int o) {
        if(o<0 || o>b.Length-2) throw new InvalidDataException();
        return BitConverter.ToUInt16(b,o);
    }
    private static uint U32(byte[] b,int o) {
        if(o<0 || o>b.Length-4) throw new InvalidDataException();
        return BitConverter.ToUInt32(b,o);
    }
    private static int Offset(byte[] b,uint rva,int table,int count,uint headers) {
        if(rva<headers && rva<b.Length) return checked((int)rva);
        for(int i=0;i<count;i++) {
            int s=checked(table+40*i);uint va=U32(b,s+12),size=U32(b,s+16),start=U32(b,s+20);
            if(rva>=va && rva-va<size) {
                ulong o=(ulong)start+(rva-va);
                if(o<(ulong)b.Length) return checked((int)o);
            }
        }
        throw new InvalidDataException();
    }
    public static bool? Exists(string file,string name) {
        try {
            FileInfo info=new FileInfo(file);
            if(!info.Exists || info.Length>16777216) return null;
            byte[] b=File.ReadAllBytes(file);
            if(b.Length>16777216 || U16(b,0)!=0x5a4d) return null;
            int pe=checked((int)U32(b,60));
            if(U32(b,pe)!=0x00004550) return null;
            int count=U16(b,pe+6),optional=pe+24,size=U16(b,pe+20);
            ushort magic=U16(b,optional);
            if(count>96 || count==0 || (magic!=0x10b && magic!=0x20b)) return null;
            int directory=optional+(magic==0x20b?112:96);
            uint headers=U32(b,optional+60),exportRva=U32(b,directory);
            if(exportRva==0) return false;
            int table=checked(optional+size),e=Offset(b,exportRva,table,count,headers);
            uint names=U32(b,e+24),namesRva=U32(b,e+32);
            if(names>65536) return null;
            int list=Offset(b,namesRva,table,count,headers);
            for(int i=0;i<(int)names;i++) {
                int n=Offset(b,U32(b,checked(list+4*i)),table,count,headers);
                int len=0;while(n+len<b.Length && len<256 && b[n+len]!=0)len++;
                if(len==256 || n+len>=b.Length) return null;
                if(System.Text.Encoding.ASCII.GetString(b,n,len)==name) return true;
            }
            return false;
        } catch { return null; }
    }
}
'@
        $system=[Environment]::GetFolderPath([Environment+SpecialFolder]::System)
        $r.api_exports.Tbsi_GetDeviceInfo=[ReadOnlyTpmExportMetadata]::Exists([IO.Path]::Combine($system,'tbs.dll'),'Tbsi_GetDeviceInfo')
        $r.api_exports.NCryptOpenStorageProvider=[ReadOnlyTpmExportMetadata]::Exists([IO.Path]::Combine($system,'ncrypt.dll'),'NCryptOpenStorageProvider')
        $r.status='observed'; $r.reason='metadata_only'
        # Recognition/readiness/reset remain UNKNOWN: runtime TPM queries could cross a service boundary.
    }
} catch [System.UnauthorizedAccessException] {
    $r.status='rejected'; $r.reason='permission_denied'
} catch {
    $r.status='unknown'; $r.reason='metadata_unavailable'
}
[Console]::WriteLine(($r | ConvertTo-Json -Depth 4 -Compress))
if ($r.status -eq 'rejected') { exit 2 }
