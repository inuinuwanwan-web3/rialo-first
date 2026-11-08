#!/usr/bin/env python3
"""Offline synthetic CLI stdout -> atomic store -> existing wrapper/analyzer."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_gated_report_analysis as previous
ROOT=Path(__file__).resolve().parents[1]
TARGET='11111111111111111111111111111111'
NOW='1970-01-01T00:00:09.000Z'

def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    unit=subprocess.run(['cargo','test','--offline','--locked','--test','safe_observation_save','--','--test-threads=2'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed',unit.stdout)
    assert unit.returncode==0 and len(counts)==1 and counts[0][1]=='0','save_unit_failed'
    build=subprocess.run(['cargo','build','--offline','--locked','--example','cdk_save_observation','--message-format=json'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    assert build.returncode==0,'offline_build_failed'
    rows=[json.loads(l) for l in build.stdout.splitlines() if l.startswith('{')]
    exes=[x['executable'] for x in rows if x.get('reason')=='compiler-artifact' and x.get('target',{}).get('name')=='cdk_save_observation' and x.get('executable')]
    assert len(exes)==1;exe=exes[0]
    one=(ROOT/'tests/fixtures/observation_metadata/synthetic-1.json').read_bytes()
    two=(ROOT/'tests/fixtures/observation_metadata/synthetic-2.json').read_bytes()
    results=[]
    with tempfile.TemporaryDirectory(prefix='rialo-safe-save-integration-') as d:
        root=Path(d);store=root/'store';store.mkdir(mode=0o700)
        def case(name,data=one,policy='synthetic-v1',now=NOW,maxage='7000',target=TARGET,code=2,expected='rejected',consumer=False):
            p=store/'observation.json';before=p.read_bytes() if p.exists() else None
            # Pipe fixture producer bytes as stdin; never run DevNet acquisition CLI.
            child=subprocess.run([exe,'--destination',str(p),'--now',now,'--max-age-ms',maxage,'--target',target,'--fixture-policy',policy],input=data,capture_output=True,timeout=15,cwd=ROOT)
            v=json.loads(child.stdout);assert child.returncode==code and v['status']==expected and v['consumer_invoked'] is consumer,(name,v)
            if expected=='rejected' and before is not None:assert p.read_bytes()==before,name
            if expected=='analyzed':assert p.read_bytes()==data and v['source_authentication']=='UNVERIFIED' and v['production_use_allowed'] is False
            results.append({'case':name,'result':'PASS','exit':child.returncode,'status':v['status'],'reason':v['reason'],'consumer_invoked':v['consumer_invoked']})
        case('first_atomic_save_analysis',code=0,expected='analyzed',consumer=True)
        case('duplicate_separate_process',code=3,expected='duplicate_skipped')
        case('malformed_preserves_committed',data=b'{')
        case('oversize_preserves_committed',data=b' '*1048577)
        case('stale_preserves_committed',maxage='6999')
        case('future_preserves_committed',now='1970-01-01T00:00:08.999Z')
        bad=json.loads(one);bad['source']['endpoint']='https://untrusted.invalid/'
        case('unknown_source',data=json.dumps(bad).encode())
        case('wrong_address',target='FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6')
        bad=json.loads(one);bad['network']='testnet';case('wrong_network',data=json.dumps(bad).encode())
        bad=json.loads(one);bad['context']['slot']=999;case('sha_mismatch',data=json.dumps(bad).encode())
        case('newer_fixture_update',data=two,policy='synthetic-v2',code=0,expected='analyzed',consumer=True)
        case('rollback_preserves_newer')
        case('second_fixture_duplicate',data=two,policy='synthetic-v2',code=3,expected='duplicate_skipped')
        old=root/'old185.json';previous.run(old);prior=json.loads(old.read_text())
    summary={'assessment':'PASS','scope':'offline synthetic policy only','isolation':isolation,
             'new_save_unit_passed':int(counts[0][0]),'new_save_unit_failed':0,
             'new_save_cli_passed':len(results),'new_save_cli_failed':0,'cases':results,
             'existing_wrapper_unit_passed':prior['new_unit_passed'],
             'existing_wrapper_cli_passed':prior['wrapper_cli_passed'],
             'existing_contract_passed':prior['previous_contract_passed'],
             'existing_e2e_passed':prior['previous_e2e_passed'],
             'existing_regression_passed':prior['previous_regression_passed'],'all_failed':0,
             'network_communications':0,'production_service_changes':0,
             'dedup_limit':'Committed bytes skip repeated automatic analysis. Crash between commit and analysis can omit analysis; no exactly-once guarantee or automatic retry.',
             'post_commit_failure':'After rename, durability uncertainty leaves a complete validated old/new state; never attempts unsafe rollback and invokes no consumer.',
             'production_authentication':'UNVERIFIED; only two pinned synthetic fixture policies supported.'}
    with output.open('x') as f:json.dump(summary,f,ensure_ascii=False,indent=2);f.write('\n')
    print(json.dumps({'save_unit':summary['new_save_unit_passed'],'save_cli':len(results),'existing':sum(prior[k] for k in ('new_unit_passed','wrapper_cli_passed','previous_contract_passed','previous_e2e_passed','previous_regression_passed')),'failed':0,'network':0}))

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
