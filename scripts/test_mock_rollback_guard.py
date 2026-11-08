#!/usr/bin/env python3
"""Mock independent-anchor attacks plus existing380, all test processes deny networking."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_persistent_mock_registry as previous
ROOT=Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    child=subprocess.run(['cargo','test','--offline','--locked','--test','mock_rollback_guard','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',child.stdout)
    if child.returncode or len(counts)!=1 or counts[0][1]!='0':
        print(child.stdout[-10000:]);print(child.stderr[-2000:]);raise RuntimeError('mock_guard_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-rollback-regression-') as folder:
        p=Path(folder)/'old.json';previous.run(p);old=json.loads(p.read_text())
    assert old['total_passed']==380 and old['total_failed']==0
    r={'assessment':'PARTIAL','scope':'OFFLINE_TEST_PARENT_MEMORY_ONLY','new_passed':int(counts[0][0]),'new_failed':0,
       'existing_passed':old['total_passed'],'existing_failed':0,'total_passed':int(counts[0][0])+old['total_passed'],'total_failed':0,
       'new_case_names':re.findall(r'^test (\w+) \.\.\. ok$',child.stdout,re.M),'ignored_child_driver':int(counts[0][2]),'new_controlled_child_kills':1,
       'isolation':isolation,'production_use_allowed':False,'independent_production_anchor_verified':False,'source_authentication':'UNVERIFIED',
       'existing_result':old,'limitations':['anchor loss/rollback/re-enrollment','legacy Registry API bypass','explicit advance is not authenticated administration','identical-content replacement is indistinguishable']}
    output.write_text(json.dumps(r,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({k:r[k] for k in ['new_passed','existing_passed','total_passed','total_failed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
