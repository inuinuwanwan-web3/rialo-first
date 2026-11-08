#!/usr/bin/env python3
"""Offline verifier tests plus the existing302 regression, under inherited seccomp."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from phase7z_regression import block_network
import test_mock_source_adapter as previous
ROOT = Path(__file__).resolve().parents[1]

def run(output):
    if output.exists():
        raise RuntimeError('output_already_exists')
    isolation = block_network()
    child = subprocess.run(['cargo', 'test', '--offline', '--locked', '--test',
                            'offline_source_verifier', '--', '--test-threads=1'],
                           cwd=ROOT, capture_output=True, text=True, timeout=180)
    counts = re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored', child.stdout)
    if child.returncode or len(counts) != 1 or counts[0][1] != '0':
        print(child.stdout[-9000:]); print(child.stderr[-3000:])
        raise RuntimeError('offline_verifier_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-verifier-regression-') as folder:
        old = Path(folder) / 'previous.json'
        previous.run(old)
        result = json.loads(old.read_text())
    total = result['new_unit_passed'] + result['new_cli_passed'] + result['existing_passed']
    assert total == 302
    report = {'assessment': 'PASS_OFFLINE_MOCK_ONLY', 'isolation': isolation,
              'new_passed': int(counts[0][0]), 'new_failed': 0, 'existing_passed': total,
              'existing_failed': 0, 'total_passed': int(counts[0][0]) + total,
              'total_failed': 0, 'production_use_allowed': False,
              'real_authentication_verified': False, 'devnet_requests': 0,
              'new_case_names': re.findall(r'^test (\w+) \.\.\. ok$', child.stdout, re.M),
              'existing_result': result}
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({k: report[k] for k in ('new_passed','existing_passed','total_passed','total_failed')}))

if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    run(parser.parse_args().output)
