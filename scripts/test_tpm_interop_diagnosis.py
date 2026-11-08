#!/usr/bin/env python3
"""Pre-Windows error classification checks plus existing442. No Windows process in tests."""
import argparse
import json
from pathlib import Path
import sys
import tempfile
import unittest
from phase7z_regression import block_network
import tpm_readonly_helper as helper
import test_tpm_readonly_helper as previous
class Cases(unittest.TestCase):
    def test_vsock_error_is_transport_failure_without_metadata(self):
        raw,error=helper._run_process([sys.executable,'-c',"import sys;sys.stderr.write('<3>WSL ERROR: UtilBindVsockAnyPort: socket failed 1');raise SystemExit(1)"])
        self.assertIsNone(raw);self.assertEqual(error,'wsl_interop_unavailable')
        r=helper.result(error);self.assertIsNone(r['metadata']);self.assertFalse(r['production_use_allowed'])
    def test_generic_process_failure_not_misclassified_as_wsl(self):
        raw,error=helper._run_process([sys.executable,'-c',"import sys;sys.stderr.write('SYNTHETIC_PROCESS_FAILURE');raise SystemExit(1)"])
        self.assertIsNone(raw);self.assertEqual(error,'helper_stopped')
    def test_error_word_in_stdout_is_not_stderr_diagnostic(self):
        raw,error=helper._run_process([sys.executable,'-c',"print('UtilBindVsockAnyPort')"])
        self.assertIsNone(error);self.assertEqual(helper.evaluate(raw,'1970-01-01T00:00:09.000Z',7000)['reason'],'invalid_json')
def run(output):
    if output.exists():raise RuntimeError('output_already_exists')
    isolation=block_network()
    with tempfile.TemporaryFile(mode='w+') as log:
        r=unittest.TextTestRunner(stream=log,verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(Cases))
        log.seek(0);detail=log.read()
    if not r.wasSuccessful():print(detail);raise RuntimeError('interop_diagnostic_tests_failed')
    with tempfile.TemporaryDirectory(prefix='rialo-interop-regression-') as folder:
        oldpath=Path(folder)/'previous.json';previous.run(oldpath);old=json.loads(oldpath.read_text())
    assert old['total_passed']==442 and old['total_failed']==0
    out={'assessment':'PARTIAL','new_passed':r.testsRun,'new_failed':0,'existing_passed':442,'existing_failed':0,
         'total_passed':442+r.testsRun,'total_failed':0,'isolation':isolation,
         'new_tests':unittest.defaultTestLoader.getTestCaseNames(Cases),'windows_processes_in_test_suite':0,
         'production_use_allowed':False,'existing_result':old}
    output.write_text(json.dumps(out,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({k:out[k] for k in ['new_passed','existing_passed','total_passed','total_failed']}))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
