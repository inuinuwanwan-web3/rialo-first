#!/usr/bin/env python3
"""Strict device-info adapter; reuses bounded WSL transport, never authorizes production."""
import base64
from datetime import datetime, timezone
import json
from pathlib import Path
import tpm_readonly_helper as transport
HELPER=Path(__file__).resolve().parent/'windows'/'tpm_device_info_readonly.ps1'
ERRORS={0:'TBS_SUCCESS',0x80284001:'TBS_E_INTERNAL_ERROR',0x80284002:'TBS_E_BAD_PARAMETER',
        0x80284003:'TBS_E_INVALID_OUTPUT_POINTER',0x80284008:'TBS_E_SERVICE_NOT_RUNNING',
        0x8028400F:'TBS_E_TPM_NOT_FOUND',0x80284010:'TBS_E_SERVICE_DISABLED',0x80284012:'TBS_E_ACCESS_DENIED'}
def rejected(reason):
    r=transport.result(reason);r['device_info']=None;r['tpm_ready']='UNKNOWN';return r

def evaluate(raw,now,max_age_ms):
    if type(max_age_ms) is not int or not 0<=max_age_ms<=86400000:return rejected('invalid_freshness_policy')
    if not isinstance(raw,bytes) or len(raw)>transport.LIMIT:return rejected('response_size_limit')
    # Reuse existing bounded JSON/nesting parser by validating the opaque payload first.
    preliminary=transport.evaluate(raw,now,max_age_ms)
    if preliminary['reason'] in ['response_size_limit','invalid_json']:return rejected(preliminary['reason'])
    try:v=json.loads(raw.decode('utf-8-sig'),object_pairs_hook=transport._unique)
    except (ValueError,UnicodeError,RecursionError):return rejected('invalid_json')
    keys={'helper_schema','scope','observed_at_utc','token_elevated','status','reason','api_call_attempts','api_return_code','api_return_hex',
          'input_size_bytes','input_struct_version','device_info','tpm_ready','nv_counter_support','production_use_allowed','independent_anchor_verified'}
    if not isinstance(v,dict) or set(v)!=keys:return rejected('invalid_device_info_shape')
    if (v['helper_schema']!='1.0' or v['scope']!='READ_ONLY_TBS_DEVICE_INFO' or type(v['token_elevated']) is not bool
        or v['status'] not in ['observed','unknown','rejected'] or v['reason'] not in ['device_info_received','tbs_api_error','elevated_token_rejected','permission_denied','probe_unavailable']
        or type(v['api_call_attempts']) is not int or v['api_call_attempts'] not in [0,1]
        or type(v['input_size_bytes']) is not int or v['input_size_bytes']!=16
        or type(v['input_struct_version']) is not int or v['input_struct_version']!=2
        or v['production_use_allowed'] is not False or v['independent_anchor_verified'] is not False
        or v['tpm_ready']!='UNKNOWN' or v['nv_counter_support']!='UNKNOWN'):return rejected('invalid_device_info_shape')
    try:
        delta=transport._timestamp(now)-transport._timestamp(v['observed_at_utc'])
        age=delta.days*86400000+delta.seconds*1000+delta.microseconds//1000
    except ValueError:return rejected('invalid_timestamp')
    if age<0:return rejected('future_timestamp')
    if age>max_age_ms:return rejected('stale_metadata')
    if v['token_elevated']:return rejected('elevated_token_rejected')
    code=v['api_return_code']
    if code is None:
        if v['device_info'] is not None or v['api_return_hex'] is not None or v['status']=='observed' or v['reason']=='device_info_received':return rejected('invalid_device_info_shape')
        out=rejected(v['reason']);out['api_error_name']='UNKNOWN';out['raw_metadata']=v;return out
    if type(code) is not int or not 0<=code<=0xffffffff or v['api_return_hex']!=f'0x{code:08X}' or v['api_call_attempts']!=1:return rejected('invalid_device_info_shape')
    out=rejected('tbs_api_error');out['api_return_code']=code;out['api_return_hex']=v['api_return_hex'];out['api_error_name']=ERRORS.get(code,'UNKNOWN_TBS_ERROR');out['raw_metadata']=v
    if code!=0:
        if v['device_info'] is not None or v['status']!='rejected' or v['reason']!='tbs_api_error':return rejected('invalid_device_info_shape')
        return out
    info=v['device_info']
    if (v['status']!='observed' or v['reason']!='device_info_received' or not isinstance(info,dict)
        or set(info)!={'structVersion','tpmVersion','tpmInterfaceType','tpmImpRevision'}
        or any(type(x) is not int or not 0<=x<=0xffffffff for x in info.values())):return rejected('invalid_device_info_shape')
    out['status']='observed';out['reason']='device_info_received';out['device_info']=info
    out['tpm_version']={1:'1.2',2:'2.0'}.get(info['tpmVersion'],'UNKNOWN')
    out['tpm_presence']='PRESENT' if info['tpmVersion'] in [1,2] else 'UNKNOWN'
    out['api_read_available']=True
    return out

def collect(max_age_ms):
    if type(max_age_ms) is not int or not 0<=max_age_ms<=86400000:return rejected('invalid_freshness_policy')
    try:source=HELPER.read_text(encoding='utf-8')
    except (OSError,UnicodeError):return rejected('helper_unavailable')
    argv=[transport.POWERSHELL,'-NoLogo','-NoProfile','-NonInteractive','-EncodedCommand',base64.b64encode(source.encode('utf-16le')).decode()]
    raw,error=transport._run_process(argv)
    if error:return rejected(error)
    now=datetime.now(timezone.utc).isoformat(timespec='milliseconds').replace('+00:00','Z')
    return evaluate(raw,now,max_age_ms)
if __name__=='__main__':
    import argparse
    p=argparse.ArgumentParser();p.add_argument('--max-age-ms',required=True,type=int);a=p.parse_args()
    out=collect(a.max_age_ms);print(json.dumps(out,ensure_ascii=False));raise SystemExit(0 if out['status']=='observed' else 2)
