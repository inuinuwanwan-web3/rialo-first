#!/usr/bin/env python3
"""Offline counter/binding model only. Run existing479 separately; never launches Windows."""
import argparse
import json
from pathlib import Path
import re
import subprocess
from phase7z_regression import block_network
ROOT = Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():
        raise RuntimeError('output_already_exists')
    isolation = block_network()
    child = subprocess.run(['cargo','test','--offline','--locked','--test','mock_nv_counter_anchor','--','--test-threads=1'], cwd=ROOT, capture_output=True, text=True, timeout=180)
    counts = re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored', child.stdout)
    if child.returncode or len(counts) != 1 or counts[0][1] != '0':
        print(child.stdout[-12000:]); print(child.stderr[-2500:])
        raise RuntimeError('mock_counter_tests_failed')
    cases = re.findall(r'^test (\w+) \.\.\. ok$', child.stdout, re.M)
    limitations = [name for name in cases if name.startswith('limitation_')]
    result = {'assessment':'PARTIAL','scope':'OFFLINE_COUNTER_PLUS_SEPARATELY_RETAINED_BINDING_JOURNAL_ORACLE',
              'passed':int(counts[0][0]),'failed':0,'skipped':int(counts[0][2]),'case_names':cases,
              'limitation_assertions':limitations,'limitation_defense_status':'NOT PROTECTED',
              'limitation_assertions_are_not_successful_defenses':True,
              'isolation':isolation,'tpm_calls':0,'network_communications':0,
              'independent_production_anchor_verified':False,'production_use_allowed':False}
    output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({k:result[k] for k in ['passed','failed','skipped','limitation_assertions','production_use_allowed']}))
if __name__ == '__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
