#!/usr/bin/env python3
"""Provider contract fixture and all existing556, entirely offline; no real credentials."""
import argparse,json,re,subprocess,tempfile
from pathlib import Path
from phase7z_regression import block_network
import test_mock_external_anchor as previous
ROOT=Path(__file__).resolve().parents[1]
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    p=subprocess.run(['cargo','test','--offline','--locked','--test','anchor_provider_fixture','--','--test-threads=1'],cwd=ROOT,capture_output=True,text=True,timeout=180)
    c=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',p.stdout)
    if p.returncode or len(c)!=1 or c[0][1]!='0':
        print(p.stdout[-14000:]);print(p.stderr[-3000:]);raise RuntimeError('provider_contract_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-provider-contract-') as folder:
        oldfile=Path(folder)/'existing.json';previous.run(oldfile);old=json.loads(oldfile.read_text())
    assert old['total_passed']==556 and old['total_failed']==0
    result={'date':'2026-11-08','assessment':'PARTIAL','new_passed':int(c[0][0]),'new_failed':0,'new_skipped':int(c[0][2]),
        'new_cases':re.findall(r'^test (\w+) \.\.\. ok$',p.stdout,re.M),'existing_passed':556,'existing_failed':0,'existing_skipped':5,
        'skipped_reason':'Internal child drivers explicitly launched by parent tests, excluded from passed count.',
        'total_passed':556+int(c[0][0]),'total_failed':0,'isolation':isolation,'production_use_allowed':False,
        'independent_trust_root_established':False,'real_authentication':'UNVERIFIED','transport_test_scope':'Simulated origin and elapsed time only, not real network timeout/TLS',
        'native_tpm_calls':0,'network_communications':0,'existing_result':old}
    output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n');print(json.dumps({k:result[k] for k in ['new_passed','new_failed','new_skipped','existing_passed','existing_failed','existing_skipped','total_passed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
