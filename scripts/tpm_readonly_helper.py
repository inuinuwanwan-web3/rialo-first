#!/usr/bin/env python3
"""Bounded one-shot WSL metadata launcher. No TPM/service/consumer calls or escalation."""
import argparse
import base64
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import time
LIMIT=65536
POWERSHELL='/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe'
HELPER=Path(__file__).resolve().parent/'windows'/'tpm_readonly_metadata.ps1'

def result(reason, status='rejected'):
    return {'status':status,'reason':reason,'metadata':None,'source_authentication':'UNVERIFIED',
            'production_use_allowed':False,'rollback_protection_verified':False,
            'independent_anchor_verified':False,'nv_counter_support':'UNKNOWN','consumer_invoked':False}

def _unique(pairs):
    out={}
    for k,v in pairs:
        if k in out:raise ValueError('duplicate')
        out[k]=v
    return out

def _timestamp(value):
    if not isinstance(value,str) or not re.fullmatch(r'\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z',value):raise ValueError('timestamp')
    return datetime.strptime(value,'%Y-%m-%dT%H:%M:%S.%fZ').replace(tzinfo=timezone.utc)

def evaluate(raw, now, max_age_ms):
    if type(max_age_ms) is not int or not 0<=max_age_ms<=86400000:return result('invalid_freshness_policy')
    if not isinstance(raw,bytes) or len(raw)>LIMIT:return result('response_size_limit')
    # Bound nesting before JSON decoding, including when other test runners raise recursion limits.
    depth=0;quoted=False;escaped=False
    for byte in raw:
        if quoted:
            if escaped:escaped=False
            elif byte==92:escaped=True
            elif byte==34:quoted=False
        elif byte==34:quoted=True
        elif byte in (123,91):
            depth+=1
            if depth>16:return result('invalid_json')
        elif byte in (125,93):depth-=1
    try:v=json.loads(raw.decode('utf-8-sig'),object_pairs_hook=_unique,parse_constant=lambda _:(_ for _ in ()).throw(ValueError()))
    except (ValueError,UnicodeError,RecursionError,OverflowError):return result('invalid_json')
    keys={'helper_schema','scope','observed_at_utc','token_elevated','status','reason','tpm_recognition','tpm_ready','reset_state','api_exports'}
    reasons={'metadata_only','elevated_token_rejected','permission_denied','api_unavailable','tpm_not_found','metadata_unavailable'}
    if not isinstance(v,dict) or set(v)!=keys:return result('invalid_metadata_shape')
    if any(not isinstance(v[k],str) for k in ['helper_schema','scope','status','reason','tpm_recognition','tpm_ready','reset_state']):return result('invalid_metadata_shape')
    if (v['helper_schema']!='1.0' or v['scope']!='READ_ONLY_CAPABILITY_METADATA' or type(v['token_elevated']) is not bool
        or v['status'] not in ['observed','unknown','rejected'] or v['reason'] not in reasons
        or v['tpm_recognition'] not in ['PRESENT','NOT_PRESENT','UNKNOWN']
        or v['tpm_ready'] not in ['READY','NOT_READY','UNKNOWN'] or v['reset_state'] not in ['SUSPECTED','UNKNOWN']
        or not isinstance(v['api_exports'],dict) or set(v['api_exports'])!={'Tbsi_GetDeviceInfo','NCryptOpenStorageProvider'}
        or any(x is not None and type(x) is not bool for x in v['api_exports'].values())):return result('invalid_metadata_shape')
    try:
        delta=_timestamp(now)-_timestamp(v['observed_at_utc'])
        age=delta.days*86400000+delta.seconds*1000+delta.microseconds//1000
    except ValueError:return result('invalid_timestamp')
    if age<0:return result('future_timestamp')
    if age>max_age_ms:return result('stale_metadata')
    if v['token_elevated']:return result('elevated_token_rejected')
    if v['status']=='rejected':return result(v['reason'])
    if v['reset_state']=='SUSPECTED':return result('reset_suspected')
    if v['tpm_recognition']=='NOT_PRESENT':out=result('tpm_not_found','unavailable')
    elif v['api_exports']['Tbsi_GetDeviceInfo'] is False:out=result('api_unavailable','unavailable')
    elif v['status']=='unknown':out=result('capability_unknown','unknown')
    else:out=result('metadata_only','metadata_only')
    out['metadata']=v
    return out

def _run_process(argv, timeout=10.0):
    if not 0<timeout<=10:return None,'invalid_timeout'
    try:p=subprocess.Popen(argv,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
    except PermissionError:return None,'permission_denied'
    except (OSError,ValueError):return None,'helper_unavailable'
    deadline=time.monotonic()+timeout;selector=selectors.DefaultSelector();chunks=[];total=0;interop_error=False
    for stream in [p.stdout,p.stderr]:selector.register(stream,selectors.EVENT_READ)
    try:
        while selector.get_map():
            remaining=deadline-time.monotonic()
            if remaining<=0:return None,'helper_timeout'
            for key,_ in selector.select(min(remaining,0.05)):
                data=os.read(key.fileobj.fileno(),4096)
                if not data:selector.unregister(key.fileobj);continue
                total+=len(data)
                if total>LIMIT:return None,'response_size_limit'
                if key.fileobj is p.stdout:chunks.append(data)
                elif b'UtilBindVsockAnyPort' in data:interop_error=True
        remaining=deadline-time.monotonic()
        if remaining<=0:return None,'helper_timeout'
        try:code=p.wait(timeout=remaining)
        except subprocess.TimeoutExpired:return None,'helper_timeout'
        raw=b''.join(chunks)
        if interop_error:return None,'wsl_interop_unavailable'
        if not raw.strip():return None,'helper_stopped' if code else 'empty_response'
        if code not in [0,2]:return None,'helper_stopped'
        return raw,None
    finally:
        selector.close()
        if p.poll() is None:
            try:os.killpg(p.pid,signal.SIGKILL)
            except ProcessLookupError:pass
        p.wait();p.stdout.close();p.stderr.close()

def collect(max_age_ms, timeout=10.0):
    # Executable and script are fixed; no shell, arbitrary command, URL, retry or escalation.
    if type(max_age_ms) is not int or not 0<=max_age_ms<=86400000:return result('invalid_freshness_policy')
    try:script=HELPER.read_text(encoding='utf-8')
    except (OSError,UnicodeError):return result('helper_unavailable')
    argv=[POWERSHELL,'-NoLogo','-NoProfile','-NonInteractive','-EncodedCommand',base64.b64encode(script.encode('utf-16le')).decode('ascii')]
    raw,error=_run_process(argv,timeout)
    if error:return result(error)
    now=datetime.now(timezone.utc).isoformat(timespec='milliseconds').replace('+00:00','Z')
    return evaluate(raw,now,max_age_ms)

if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--max-age-ms',required=True,type=int)
    args=parser.parse_args();out=collect(args.max_age_ms);print(json.dumps(out,ensure_ascii=False))
    raise SystemExit(0 if out['status']=='metadata_only' else 2)
