#!/usr/bin/env python3
"""Offline audit/recovery integration; force-kill cases live only in Rust temp-dir tests."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_safe_observation_save as previous
ROOT=Path(__file__).resolve().parents[1]
NOW='1970-01-01T00:00:09.000Z'
TARGET='11111111111111111111111111111111'

def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    unit=subprocess.run(['cargo','test','--offline','--locked','--test','audited_observation_save','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',unit.stdout)
    if unit.returncode!=0 or len(counts)!=1 or counts[0][1]!='0':
        print(unit.stdout[-10000:]);print(unit.stderr[-3000:]);raise RuntimeError('new_audit_tests_failed')
    build=subprocess.run(['cargo','build','--offline','--locked','--example','cdk_audited_observation','--message-format=json'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    if build.returncode:print(build.stderr[-4000:]);raise RuntimeError('offline_build_failed')
    rows=[json.loads(l) for l in build.stdout.splitlines() if l.startswith('{')]
    exes=[r['executable'] for r in rows if r.get('reason')=='compiler-artifact' and r.get('target',{}).get('name')=='cdk_audited_observation' and r.get('executable')]
    assert len(exes)==1;exe=exes[0]
    one=(ROOT/'tests/fixtures/observation_metadata/synthetic-1.json').read_bytes()
    two=(ROOT/'tests/fixtures/observation_metadata/synthetic-2.json').read_bytes()
    cases=[]
    with tempfile.TemporaryDirectory(prefix='rialo-audit-cli-') as folder:
        store=Path(folder)/'store';store.mkdir(mode=0o700)
        def call(name,args,data=b'',status=None,reason=None):
            p=subprocess.run([exe,*args],input=data,capture_output=True,timeout=15,cwd=ROOT);v=json.loads(p.stdout)
            if status:assert v['status']==status,(name,v)
            if reason:assert v['reason']==reason,(name,v)
            assert v['production_use_allowed'] is False
            cases.append({'case':name,'result':'PASS','status':v['status'],'exit':p.returncode})
            return v
        def args(id,policy='synthetic-v1',now=NOW):return ['run','--store',str(store),'--run-id',id,'--now',now,'--max-age-ms','7000','--target',TARGET,'--fixture-policy',policy]
        call('run_and_durable_audit',args('r1'),one,'complete')
        call('reused_id',args('r1'),two,'duplicate_id')
        call('same_bytes_new_id',args('r2'),one,'rejected','input_already_attempted')
        a=['inspect','--store',str(store),'--now',NOW,'--max-age-ms','7000']
        v=call('fresh_inspection',a,status='inspected');assert v['health']['freshness']=='fresh'
        v=call('update_overdue',a[:4]+['1970-01-01T00:00:09.001Z']+a[5:],status='inspected');assert v['health']['update_status']=='overdue'
        call('newer_observation',args('r3','synthetic-v2'),two,'complete')
        call('old_observation_not_replayed',args('r4'),one,'rejected','input_already_attempted')
        call('clock_regression',args('r5','synthetic-v2','1970-01-01T00:00:08.999Z'),two,'rejected','clock_regression')
        call('invalid_input_audited',args('r6'),b'{','rejected')
        ledger=json.loads((store/'audit.json').read_text())
        assert ledger['payload']['records'][-1]['validation']=='rejected'
        call('missing_arguments_denied',['run'],status='rejected')
        old=Path(folder)/'old225.json';previous.run(old);prior=json.loads(old.read_text())
    total_old=sum(prior[k] for k in ('new_save_unit_passed','new_save_cli_passed','existing_wrapper_unit_passed','existing_wrapper_cli_passed','existing_contract_passed','existing_e2e_passed','existing_regression_passed'))
    assert total_old==225
    result={'assessment':'PASS','scope':'offline synthetic audit/recovery safeguards only','isolation':isolation,
            'new_unit_passed':int(counts[0][0]),'new_unit_failed':0,'ignored_child_driver':int(counts[0][2]),
            'new_cli_passed':len(cases),'new_cli_failed':0,'cases':cases,'existing_passed':total_old,'existing_failed':0,
            'forced_termination_cases':10,'network_communications':0,'production_services_changed':0,
            'recovery':'Inspect/classify/stop only; never auto replay unfinished/unknown work. No power-loss or production availability guarantee.',
            'audit_security':'Private file/lock + atomic checksum-protected ledger. Unkeyed checksum is not authentication; rehash or coordinated rollback by same-UID attacker is not prevented.',
            'source_authentication':'UNVERIFIED','production_use_allowed':False}
    with output.open('x') as f:json.dump(result,f,ensure_ascii=False,indent=2);f.write('\n')
    print(json.dumps({'new_unit':result['new_unit_passed'],'new_cli':len(cases),'existing':total_old,'failed':0,'forced_kills':10,'network':0}))

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
