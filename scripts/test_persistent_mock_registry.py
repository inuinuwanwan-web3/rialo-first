#!/usr/bin/env python3
"""Isolated persistent Mock registry suite and existing334 regression. No external network."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_offline_source_verifier as previous
ROOT=Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    child=subprocess.run(['cargo','test','--offline','--locked','--test','persistent_mock_registry','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=240)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',child.stdout)
    if child.returncode or len(counts)!=1 or counts[0][1]!='0':
        print(child.stdout[-12000:]);print(child.stderr[-2400:]);raise RuntimeError('registry_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-persistent-registry-runner-') as folder:
        p=Path(folder)/'existing.json';previous.run(p);old=json.loads(p.read_text())
    assert old['total_passed']==334 and old['total_failed']==0
    result={'assessment':'PARTIAL; local offline implementation PASS, coordinated data+witness rollback unprotected',
        'scope':'OFFLINE_MOCK_ONLY','new_passed':int(counts[0][0]),'new_failed':0,'existing_passed':old['total_passed'],'existing_failed':0,
        'total_passed':int(counts[0][0])+old['total_passed'],'total_failed':0,'ignored_child_driver':int(counts[0][2]),
        'new_actual_sigkill_checkpoints':21,'new_cross_process_restart_children':4,
        'isolation':isolation,'new_case_names':re.findall(r'^test (\w+) \.\.\. ok$',child.stdout,re.M),
        'production_use_allowed':False,'source_authentication':'UNVERIFIED','devnet_requests':0,'existing_result':old}
    output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({k:result[k] for k in ['new_passed','existing_passed','total_passed','total_failed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
