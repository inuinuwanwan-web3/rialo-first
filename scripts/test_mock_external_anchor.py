#!/usr/bin/env python3
"""Logical external authority fixture + existing528; inherited seccomp forbids networking."""
import argparse,json,re,subprocess,tempfile
from pathlib import Path
from phase7z_regression import block_network
import test_persistent_mock_nv_counter as previous
ROOT=Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    child=subprocess.run(['cargo','test','--offline','--locked','--test','mock_external_anchor','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',child.stdout)
    if child.returncode or len(counts)!=1 or counts[0][1]!='0':
        print(child.stdout[-15000:]);print(child.stderr[-3500:]);raise RuntimeError('external_anchor_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-external-anchor-regression-') as folder:
        p=Path(folder)/'old.json';previous.run(p);old=json.loads(p.read_text())
    assert old['total_passed']==528 and old['total_failed']==0
    cases=re.findall(r'^test (\w+) \.\.\. ok$',child.stdout,re.M)
    result={'date':'2026-11-08','assessment':'PARTIAL','scope':'LOGICALLY_SEPARATE_MOCK_AUTHORITY_WITH_PARENT_RETAINED_TIP',
        'new_passed':int(counts[0][0]),'new_failed':0,'new_skipped':int(counts[0][2]),'new_case_names':cases,
        'ignored_reason':'Internal authority_child is explicitly invoked by parent cases, not counted as passed.',
        'existing_passed':528,'existing_failed':0,'existing_skipped':4,'total_passed':528+int(counts[0][0]),'total_failed':0,
        'limitations':[n for n in cases if n.startswith('limitation_')],'limitations_are_not_defense_success':True,
        'new_expected_sigkill_count':3,'isolation':isolation,'native_tpm_calls':0,'devnet_requests':0,
        'production_use_allowed':False,'independent_trust_root_established':False,'existing_result':old}
    output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({k:result[k] for k in ['new_passed','new_failed','new_skipped','existing_passed','existing_failed','existing_skipped','total_passed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
