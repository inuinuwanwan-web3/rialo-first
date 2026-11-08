#!/usr/bin/env python3
"""Mock and bounded local-process tests, then all existing407 under inherited seccomp."""
import argparse
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from phase7z_regression import block_network
import tpm_readonly_helper as helper
import test_mock_rollback_guard as previous
NOW='1970-01-01T00:00:09.000Z'
FIXTURE={'helper_schema':'1.0','scope':'READ_ONLY_CAPABILITY_METADATA','observed_at_utc':'1970-01-01T00:00:02.000Z',
 'token_elevated':False,'status':'observed','reason':'metadata_only','tpm_recognition':'PRESENT','tpm_ready':'READY',
 'reset_state':'UNKNOWN','api_exports':{'Tbsi_GetDeviceInfo':True,'NCryptOpenStorageProvider':True}}
class Cases(unittest.TestCase):
    def evaluate(self,**changes):
        v=copy.deepcopy(FIXTURE);v.update(changes)
        return helper.evaluate(json.dumps(v).encode(),NOW,7000)
    def test_available_mock_never_proves_anchor(self):
        r=self.evaluate();self.assertEqual(r['status'],'metadata_only')
        for k in ['production_use_allowed','rollback_protection_verified','independent_anchor_verified','consumer_invoked']:self.assertIs(r[k],False)
    def test_unavailable_tpm(self):self.assertEqual(self.evaluate(tpm_recognition='NOT_PRESENT',tpm_ready='UNKNOWN')['reason'],'tpm_not_found')
    def test_permission_denied(self):self.assertEqual(self.evaluate(status='rejected',reason='permission_denied')['reason'],'permission_denied')
    def test_unsupported_api(self):self.assertEqual(self.evaluate(api_exports={'Tbsi_GetDeviceInfo':False,'NCryptOpenStorageProvider':None})['reason'],'api_unavailable')
    def test_unknown_metadata(self):self.assertEqual(self.evaluate(status='unknown',reason='metadata_unavailable')['status'],'unknown')
    def test_unknown_readiness_is_not_fresh_state_proof(self):
        r=self.evaluate(tpm_recognition='UNKNOWN',tpm_ready='UNKNOWN');self.assertEqual(r['nv_counter_support'],'UNKNOWN');self.assertFalse(r['rollback_protection_verified'])
    def test_elevated_token_rejected(self):self.assertEqual(self.evaluate(token_elevated=True)['reason'],'elevated_token_rejected')
    def test_reset_suspected(self):self.assertEqual(self.evaluate(reset_state='SUSPECTED')['reason'],'reset_suspected')
    def test_invalid_json(self):self.assertEqual(helper.evaluate(b'{',NOW,7000)['reason'],'invalid_json')
    def test_missing_field(self):
        v=copy.deepcopy(FIXTURE);v.pop('tpm_ready');self.assertEqual(helper.evaluate(json.dumps(v).encode(),NOW,7000)['reason'],'invalid_metadata_shape')
    def test_unknown_field(self):self.assertEqual(self.evaluate(authenticated=True)['reason'],'invalid_metadata_shape')
    def test_wrong_type(self):self.assertEqual(self.evaluate(token_elevated='false')['reason'],'invalid_metadata_shape')
    def test_unhashable_reason(self):self.assertEqual(self.evaluate(reason={})['reason'],'invalid_metadata_shape')
    def test_wrong_export_type(self):self.assertEqual(self.evaluate(api_exports={'Tbsi_GetDeviceInfo':1,'NCryptOpenStorageProvider':True})['reason'],'invalid_metadata_shape')
    def test_duplicate_keys(self):
        raw=json.dumps(FIXTURE).replace('{','{"token_elevated":false,',1).encode();self.assertEqual(helper.evaluate(raw,NOW,7000)['reason'],'invalid_json')
    def test_excessively_nested_json(self):
        r=helper.evaluate(b'['*2000+b'0'+b']'*2000,NOW,7000)
        self.assertEqual(r['status'],'rejected');self.assertFalse(r['consumer_invoked']);self.assertIn(r['reason'],['invalid_json','invalid_metadata_shape'])
    def test_nan(self):self.assertEqual(helper.evaluate(b'{"x":NaN}',NOW,7000)['reason'],'invalid_json')
    def test_oversized(self):self.assertEqual(helper.evaluate(b' '*65537,NOW,7000)['reason'],'response_size_limit')
    def test_invalid_utf8(self):self.assertEqual(helper.evaluate(b'\xff',NOW,7000)['reason'],'invalid_json')
    def test_old_metadata(self):
        raw=json.dumps(FIXTURE).encode();self.assertEqual(helper.evaluate(raw,'1970-01-01T00:00:09.001Z',7000)['reason'],'stale_metadata')
    def test_future_timestamp(self):self.assertEqual(self.evaluate(observed_at_utc='1970-01-01T00:00:09.001Z')['reason'],'future_timestamp')
    def test_invalid_timestamp(self):self.assertEqual(self.evaluate(observed_at_utc='invalid')['reason'],'invalid_timestamp')
    def test_missing_timestamp(self):self.assertEqual(self.evaluate(observed_at_utc=None)['reason'],'invalid_timestamp')
    def test_invalid_freshness_limit(self):self.assertEqual(helper.evaluate(b'{}',NOW,True)['reason'],'invalid_freshness_policy')
    def test_simultaneous_registry_checkpoint_rollback_not_certified(self):
        # Same fresh metadata before/after a synthetic disk rollback cannot attest history.
        before=self.evaluate();after=self.evaluate();self.assertEqual(before,after);self.assertFalse(after['rollback_protection_verified'])
    def test_process_success_bounded(self):
        raw,error=helper._run_process([sys.executable,'-c','print("{}")']);self.assertIsNone(error);self.assertEqual(raw.strip(),b'{}')
    def test_helper_stop(self):
        _,e=helper._run_process([sys.executable,'-c','raise SystemExit(7)']);self.assertEqual(e,'helper_stopped')
    def test_helper_timeout(self):
        _,e=helper._run_process([sys.executable,'-c','import time;time.sleep(20)'],timeout=0.1);self.assertEqual(e,'helper_timeout')
    def test_process_size_limit(self):
        _,e=helper._run_process([sys.executable,'-c','print("x"*70000)']);self.assertEqual(e,'response_size_limit')
    def test_process_permission_denied(self):
        with patch.object(subprocess,'Popen',side_effect=PermissionError()):self.assertEqual(helper._run_process(['fixed'])[1],'permission_denied')
    def test_no_retry_after_failure(self):
        with patch.object(helper,'_run_process',return_value=(None,'helper_timeout')) as run:
            self.assertEqual(helper.collect(7000)['reason'],'helper_timeout');self.assertEqual(run.call_count,1)
    def test_invalid_policy_does_not_launch(self):
        with patch.object(helper,'_run_process') as run:helper.collect(-1);run.assert_not_called()
    def test_stderr_not_exposed(self):
        raw,e=helper._run_process([sys.executable,'-c','import sys;sys.stderr.write("SYNTHETIC_TOKEN_MUST_NOT_LEAK");raise SystemExit(3)'])
        self.assertIsNone(raw);self.assertNotIn('SYNTHETIC_TOKEN',json.dumps(helper.result(e)))
    def test_windows_script_is_service_free_metadata_only(self):
        s=helper.HELPER.read_text()
        for forbidden in ['DllImport','Get-Tpm','Get-CimInstance','Get-Service','New-Service','Tbsip_Submit_Command','Initialize-Tpm','Clear-Tpm','NCryptCreatePersistedKey','RunAs','Invoke-Expression','WebClient']:
            self.assertNotIn(forbidden,s)
        self.assertIn('elevated_token_rejected',s);self.assertIn('File.ReadAllBytes',s)
    def test_arbitrary_command_not_exposed_by_cli(self):
        s=Path(helper.__file__).read_text();self.assertNotIn('shell=True',s);self.assertNotIn("add_argument('--command'",s)

def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    with tempfile.TemporaryFile(mode='w+') as log:
        tests=unittest.defaultTestLoader.loadTestsFromTestCase(Cases)
        result=unittest.TextTestRunner(stream=log,verbosity=2).run(tests)
        log.seek(0);text=log.read()
    if not result.wasSuccessful():print(text);raise RuntimeError('helper_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-tpm-helper-regression-') as folder:
        p=Path(folder)/'previous.json';previous.run(p);old=json.loads(p.read_text())
    assert old['total_passed']==407 and old['total_failed']==0
    r={'assessment':'PARTIAL','scope':'READ_ONLY_CAPABILITY_METADATA; runtime TPM/NV UNKNOWN','new_passed':result.testsRun,'new_failed':0,
       'existing_passed':407,'existing_failed':0,'total_passed':result.testsRun+407,'total_failed':0,'isolation':isolation,
       'new_tests':unittest.defaultTestLoader.getTestCaseNames(Cases),'production_use_allowed':False,'rollback_protection_verified':False,
       'existing_result':old,'powershell_execution_or_csharp_compilation_verified':False}
    output.write_text(json.dumps(r,ensure_ascii=False,indent=2)+'\n');print(json.dumps({k:r[k] for k in ['new_passed','existing_passed','total_passed','total_failed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
