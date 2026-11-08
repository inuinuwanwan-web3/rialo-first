#!/usr/bin/env python3
"""Process-boundary disk model plus all previous504; no Windows/TPM/network operations."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_mock_nv_counter_anchor as memory
import test_tpm_device_info_readonly as legacy
ROOT=Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    child=subprocess.run(['cargo','test','--offline','--locked','--test','persistent_mock_nv_counter','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',child.stdout)
    if child.returncode or len(counts)!=1 or counts[0][1]!='0':
        print(child.stdout[-14000:]);print(child.stderr[-3500:]);raise RuntimeError('persistent_counter_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-durable-counter-regression-') as folder:
        a=Path(folder)/'memory.json';b=Path(folder)/'legacy.json';memory.run(a);legacy.run(b)
        old_memory=json.loads(a.read_text());old=json.loads(b.read_text())
    assert old_memory['passed']==25 and old['total_passed']==479 and old['total_failed']==0
    cases=re.findall(r'^test (\w+) \.\.\. ok$',child.stdout,re.M)
    result={'date':'2026-11-08','assessment':'PARTIAL','scope':'PERSISTENT_MOCK_WITH_EXTERNALLY_RETAINED_PARENT_DIGEST',
        'new_passed':int(counts[0][0]),'new_failed':0,'new_skipped':int(counts[0][2]),'new_skipped_reason':'Internal process_driver is executed explicitly by parent tests, not counted as a normal passed test.',
        'new_case_names':cases,'limitation_cases':[n for n in cases if n.startswith('limitation_')],
        'limitation_defense_status':'NOT PROTECTED','expected_child_sigkills':7,
        'existing_passed':504,'existing_failed':0,'existing_skipped':3,'existing_skip_reason':'Three existing ignored child drivers; not counted as successes.',
        'total_passed':int(counts[0][0])+504,'total_failed':0,'isolation':isolation,
        'production_use_allowed':False,'independent_trust_root_established':False,'native_tpm_calls':0,
        'existing_memory_result':old_memory,'existing_legacy_result':old}
    output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({k:result[k] for k in ['new_passed','new_failed','new_skipped','existing_passed','existing_failed','existing_skipped','total_passed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
