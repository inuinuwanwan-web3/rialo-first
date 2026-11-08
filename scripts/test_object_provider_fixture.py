#!/usr/bin/env python3
"""Version/retention/fault model plus existing584, offline only; no provider SDK."""
import argparse,json,re,subprocess,tempfile
from pathlib import Path
from phase7z_regression import block_network
import test_anchor_provider_fixture as previous
ROOT=Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    p=subprocess.run(['cargo','test','--offline','--locked','--test','object_provider_fixture','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    c=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',p.stdout)
    if p.returncode or len(c)!=1 or c[0][1]!='0':
        print(p.stdout[-15000:]);print(p.stderr[-3500:]);raise RuntimeError('object_provider_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-object-contract-') as folder:
        f=Path(folder)/'old.json';previous.run(f);old=json.loads(f.read_text())
    assert old['total_passed']==584 and old['total_failed']==0
    cases=re.findall(r'^test (\w+) \.\.\. ok$',p.stdout,re.M)
    r={'date':'2026-11-08','assessment':'PARTIAL','new_passed':int(c[0][0]),'new_failed':0,'new_skipped':int(c[0][2]),'new_cases':cases,
       'existing_passed':584,'existing_failed':0,'existing_skipped':6,'total_passed':584+int(c[0][0]),'total_failed':0,
       'limitations':[n for n in cases if n.startswith('limitation_')],'limitations_are_not_defense_success':True,'isolation':isolation,
       'production_use_allowed':False,'independent_trust_root_established':False,'network_communications':0,'native_tpm_calls':0,
       'transport_and_retention_scope':'All elapsed times, statuses, audit inventory and Compliance enforcement are synthetic test facts, not live guarantees.',
       'existing_result':old}
    output.write_text(json.dumps(r,ensure_ascii=False,indent=2)+'\n');print(json.dumps({k:r[k] for k in ['new_passed','new_failed','new_skipped','existing_passed','existing_failed','existing_skipped','total_passed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
