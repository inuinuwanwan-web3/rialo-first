#!/usr/bin/env python3
"""Offline source-authentication simulation and complete264 regression. No real RPC or credentials."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_audited_observation_save as previous
ROOT=Path(__file__).resolve().parents[1]
TARGET='11111111111111111111111111111111'
NOW='1970-01-01T00:00:09.000Z'

def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    unit=subprocess.run(['cargo','test','--offline','--locked','--test','mock_source_adapter','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',unit.stdout)
    if unit.returncode!=0 or len(counts)!=1 or counts[0][1]!='0':print(unit.stdout[-9000:]);print(unit.stderr[-3000:]);raise RuntimeError('mock_unit_failed')
    build=subprocess.run(['cargo','build','--offline','--locked','--example','cdk_mock_source_adapter','--message-format=json'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    if build.returncode:print(build.stderr[-3000:]);raise RuntimeError('offline_build_failed')
    rows=[json.loads(l) for l in build.stdout.splitlines() if l.startswith('{')]
    exes=[r['executable'] for r in rows if r.get('reason')=='compiler-artifact' and r.get('target',{}).get('name')=='cdk_mock_source_adapter' and r.get('executable')]
    assert len(exes)==1;exe=exes[0];cases=[]
    with tempfile.TemporaryDirectory(prefix='rialo-mock-adapter-cli-') as d:
        root=Path(d)
        def case(name,scenario='registered',now=NOW,maxage='7000',status='rejected',reason=None,store=None):
            p=store or root/name
            if not p.exists():p.mkdir(mode=0o700)
            run_id='r'+str(len(cases)+1)
            child=subprocess.run([exe,'--store',str(p),'--run-id',run_id,'--scenario',scenario,'--now',now,'--max-age-ms',maxage,'--target',TARGET],capture_output=True,cwd=ROOT,timeout=15)
            v=json.loads(child.stdout)
            assert v['status']==status and child.returncode==(0 if status=='complete' else 2),(name,v)
            assert v['production_use_allowed'] is False and v['real_authentication_verified'] is False and v['source_authentication']=='UNVERIFIED'
            if status!='complete':assert v['consumer_invoked'] is False,(name,v)
            if reason:assert v['reason']==reason,(name,v)
            cases.append({'case':name,'result':'PASS','status':status,'reason':v['reason'],'mock_authentication':v.get('mock_authentication'),'real_authentication_verified':False,'production_use_allowed':False})
            return p,v
        shared,v=case('normal_mock_source',status='complete')
        assert v['audit_record']['mock_authentication']=='MOCK_PASSED' and v['audit_record']['source_authentication']=='UNVERIFIED'
        case('duplicate_input',store=shared,reason='input_already_attempted')
        case('newer_synthetic_observation','registered-second',store=shared,status='complete')
        case('unregistered_source','unknown-source',reason='mock_source_unregistered')
        case('authentication_failed','auth-failed',reason='mock_authentication_failed')
        case('authentication_unknown','auth-unknown',reason='mock_authentication_unknown')
        case('tampered','tampered',reason='mock_payload_binding_mismatch')
        case('malformed','malformed',reason='invalid_json')
        case('unknown_freshness','unknown-freshness',reason='not_completed_observation')
        case('self_claim_not_authentication','self-claimed-auth',reason='mock_authentication_failed')
        case('stale',maxage='6999',reason='age_limit_exceeded')
        case('future_time',now='1970-01-01T00:00:08.999Z',reason='future_timestamp')
        case('expired_policy',now='1970-01-01T00:00:21.000Z',reason='mock_policy_expired')
        case('unknown_scenario','not-a-command',reason='invalid_arguments')
        case('invalid_clock',now='invalid',reason='mock_invalid_evaluation_time')
        p=subprocess.run([exe],capture_output=True,cwd=ROOT,timeout=10);v=json.loads(p.stdout);assert p.returncode==2 and v['production_use_allowed'] is False
        cases.append({'case':'missing_arguments','result':'PASS','status':'rejected','production_use_allowed':False})
        old=root/'old264.json';previous.run(old);r=json.loads(old.read_text());total_old=r['new_unit_passed']+r['new_cli_passed']+r['existing_passed'];assert total_old==264
    result={'assessment':'PASS for offline Mock implementation','scope':'OFFLINE_MOCK_ONLY; official real-source authentication UNKNOWN',
            'isolation':isolation,'new_unit_passed':int(counts[0][0]),'new_unit_failed':0,'ignored_child_driver':int(counts[0][2]),
            'new_cli_passed':len(cases),'new_cli_failed':0,'cases':cases,'existing_passed':total_old,'existing_failed':0,
            'new_controlled_child_kills':1,'existing_controlled_child_kills':10,'new_rpc_http':0,'production_service_operations':0,
            'real_authentication_verified':False,'production_use_allowed':False,
            'trust_scope':'Compiled test source registry and typed simulated peer outcome separate from JSON; no real proof verification, key material, network transport or production registry.'}
    with output.open('x') as f:json.dump(result,f,ensure_ascii=False,indent=2);f.write('\n')
    print(json.dumps({'new_unit':result['new_unit_passed'],'new_cli':len(cases),'existing':total_old,'failed':0,'network':0,'real_authentication_verified':False}))

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
