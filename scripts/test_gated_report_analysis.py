#!/usr/bin/env python3
"""Real offline wrapper integration plus existing147 checks. No production source/Agent."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

from phase7z_regression import block_network
import test_agent_consumer_readiness as previous
ROOT=Path(__file__).resolve().parents[1]
TARGET='11111111111111111111111111111111'
NOW='1970-01-01T00:00:09.000Z'


def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    unit=subprocess.run(['cargo','test','--offline','--locked','--test','gated_report_analysis','--','--test-threads=2'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed',unit.stdout)
    assert unit.returncode==0 and len(counts)==1 and counts[0][1]=='0', 'new_unit_tests_failed'
    build=subprocess.run(['cargo','build','--offline','--locked','--example','cdk_gated_report_analysis','--message-format=json'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    assert build.returncode==0,'build_failed'
    rows=[json.loads(l) for l in build.stdout.splitlines() if l.startswith('{')]
    executables=[r['executable'] for r in rows if r.get('reason')=='compiler-artifact' and r.get('target',{}).get('name')=='cdk_gated_report_analysis' and r.get('executable')]
    assert len(executables)==1;exe=executables[0]
    fixture=(ROOT/'tests/fixtures/observation_metadata/synthetic-1.json').read_bytes()
    results=[]
    with tempfile.TemporaryDirectory(prefix='rialo-wrapper-integration-') as d:
        d=Path(d)
        def change(fn):
            v=json.loads(fixture);fn(v);return json.dumps(v).encode()
        def case(name,raw=fixture,now=NOW,maxage='7000',target=TARGET,policy='synthetic-v1',allow=False,path_override=None):
            path=d/(name+'.json');path.write_bytes(raw)
            digest=hashlib.sha256(path.read_bytes()).hexdigest()
            r=subprocess.run([exe,'--input',str(path_override or path),'--now',now,'--max-age-ms',maxage,'--target',target,'--fixture-policy',policy],cwd=ROOT,capture_output=True,timeout=15)
            o=json.loads(r.stdout)
            assert (o['status']=='analyzed') is allow,name
            assert r.returncode==(0 if allow else 2),name
            assert o['consumer_invoked'] is allow,name
            assert all(o[k] is False for k in ('source_authentication_verified','account_existence_verified','transaction_success_verified','action_authorized')),name
            if allow:assert o['analysis']['total_reports']==1 and o['analysis']['not_found']==1
            else:assert o['analysis'] is None
            assert hashlib.sha256(path.read_bytes()).hexdigest()==digest,name
            results.append({'case':name,'result':'PASS','exit':r.returncode,'reason':o['reason'],'consumer_invoked':o['consumer_invoked'],'source_unchanged':True})
            return o
        admitted=case('normal_fresh_absence',allow=True)
        case('stale',maxage='6999')
        case('unknown',raw=change(lambda v:v.update(query_attempted=False)))
        case('future',now='1970-01-01T00:00:08.999Z')
        case('wrong_target',target='FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6')
        case('unknown_source',raw=change(lambda v:v['source'].update(endpoint='https://untrusted.invalid/')))
        case('tampered_slot',raw=change(lambda v:v['context'].update(slot=999)))
        case('bad_json',raw=b'{')
        case('missing_field',raw=change(lambda v:v.pop('timestamp_utc')))
        case('cached_gate_as_input',raw=json.dumps(admitted['gate']).encode())
        case('same_input_later',now='1970-01-01T00:00:09.001Z')
        case('unknown_policy',policy='production')
        case('bad_policy_time',now='not-a-time')
        case('size_limit',raw=b' '*1048577)
        target_file=d/'target.json';target_file.write_bytes(fixture)
        link=d/'link.json';link.symlink_to(target_file)
        case('symlink_rejected',path_override=link)
        case('injected_command_field',raw=change(lambda v:v.update(command='arbitrary-program')))
        old=d/'previous.json';previous.run(old);prior=json.loads(old.read_text())
    summary={'assessment':'PASS','scope':'offline fixture-only wrapper integration',
             'isolation':isolation,'new_unit_passed':int(counts[0][0]),'new_unit_failed':0,
             'wrapper_cli_passed':len(results),'wrapper_cli_failed':0,'cases':results,
             'previous_contract_passed':prior['new_contract_passed'],'previous_e2e_passed':prior['reused_e2e_passed'],
             'previous_regression_passed':prior['regression_passed'],'previous_failed':prior['all_failed'],
             'network_communications':0,'production_services_changed':0,
             'consumer':'Existing offline_reports::analyze, same implementation as report_analysis; no subprocess command selected by input.',
             'trust_limit':'Explicit compiled synthetic-v1 fixture identity/source/hash policy only. No production acquisition authentication or live consumer connection.',
             'threshold':'Explicit test max-age7000ms, not a production SLO'}
    with output.open('x') as f:json.dump(summary,f,ensure_ascii=False,indent=2);f.write('\n')
    print(json.dumps({k:summary[k] for k in ('new_unit_passed','wrapper_cli_passed','previous_contract_passed','previous_e2e_passed','previous_regression_passed','network_communications')}))


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
