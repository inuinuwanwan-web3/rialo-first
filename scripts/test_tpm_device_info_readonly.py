#!/usr/bin/env python3
"""Synthetic device-info results and all previous445; no Windows process/TPM in test suite."""
import argparse
import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from phase7z_regression import block_network
import tpm_device_info_readonly as device
import test_tpm_interop_diagnosis as previous
NOW='1970-01-01T00:00:09.000Z'
FIXTURE={'helper_schema':'1.0','scope':'READ_ONLY_TBS_DEVICE_INFO','observed_at_utc':'1970-01-01T00:00:02.000Z',
 'token_elevated':False,'status':'observed','reason':'device_info_received','api_call_attempts':1,
 'api_return_code':0,'api_return_hex':'0x00000000','input_size_bytes':16,'input_struct_version':2,
 'device_info':{'structVersion':1,'tpmVersion':2,'tpmInterfaceType':3,'tpmImpRevision':0},
 'tpm_ready':'UNKNOWN','nv_counter_support':'UNKNOWN','production_use_allowed':False,'independent_anchor_verified':False}
class Cases(unittest.TestCase):
 def evaluate(self,**changes):
  v=copy.deepcopy(FIXTURE);v.update(changes);return device.evaluate(json.dumps(v).encode(),NOW,7000)
 def error(self,code):return self.evaluate(status='rejected',reason='tbs_api_error',api_return_code=code,api_return_hex=f'0x{code:08X}',device_info=None)
 def test_success_is_actual_response_not_anchor(self):
  r=self.evaluate();self.assertEqual(r['tpm_version'],'2.0');self.assertEqual(r['api_error_name'],'TBS_SUCCESS');self.assertEqual(r['status'],'observed')
  for k in ['production_use_allowed','independent_anchor_verified','rollback_protection_verified','consumer_invoked']:self.assertIs(r[k],False)
 def test_input_and_output_struct_versions_distinct(self):
  r=self.evaluate();self.assertEqual(r['raw_metadata']['input_struct_version'],2);self.assertEqual(r['device_info']['structVersion'],1)
 def test_reserved_fields_not_identity(self):
  r=self.evaluate();self.assertNotIn('device_id',r);self.assertNotIn('counter',r);self.assertEqual(r['tpm_ready'],'UNKNOWN')
 def test_access_denied(self):self.assertEqual(self.error(0x80284012)['api_error_name'],'TBS_E_ACCESS_DENIED')
 def test_not_found(self):self.assertEqual(self.error(0x8028400F)['api_error_name'],'TBS_E_TPM_NOT_FOUND')
 def test_bad_parameter(self):self.assertEqual(self.error(0x80284002)['api_error_name'],'TBS_E_BAD_PARAMETER')
 def test_service_error_never_starts_service(self):self.assertEqual(self.error(0x80284008)['status'],'rejected')
 def test_unknown_api_error(self):
  r=self.error(0xDEADBEEF);self.assertEqual(r['api_error_name'],'UNKNOWN_TBS_ERROR');self.assertEqual(r['api_return_code'],0xDEADBEEF)
 def test_elevated_refusal(self):self.assertEqual(self.evaluate(token_elevated=True)['reason'],'elevated_token_rejected')
 def test_no_api_result_unknown(self):
  r=self.evaluate(status='unknown',reason='probe_unavailable',api_call_attempts=0,api_return_code=None,api_return_hex=None,device_info=None);self.assertEqual(r['status'],'rejected');self.assertEqual(r['api_error_name'],'UNKNOWN')
 def test_missing_return_not_success(self):self.assertEqual(self.evaluate(api_return_code=None,api_return_hex=None,device_info=None)['reason'],'invalid_device_info_shape')
 def test_hex_code_mismatch(self):self.assertEqual(self.evaluate(api_return_hex='0x00000001')['reason'],'invalid_device_info_shape')
 def test_second_call_refused_by_schema(self):self.assertEqual(self.evaluate(api_call_attempts=2)['reason'],'invalid_device_info_shape')
 def test_wrong_size(self):self.assertEqual(self.evaluate(input_size_bytes=8)['reason'],'invalid_device_info_shape')
 def test_input_version_wrong(self):self.assertEqual(self.evaluate(input_struct_version=1)['reason'],'invalid_device_info_shape')
 def test_unsupported_returned_tpm_version(self):
  info=copy.deepcopy(FIXTURE['device_info']);info['tpmVersion']=99;r=self.evaluate(device_info=info);self.assertEqual(r['tpm_version'],'UNKNOWN');self.assertFalse(r['independent_anchor_verified'])
 def test_output_field_type(self):
  info=copy.deepcopy(FIXTURE['device_info']);info['tpmVersion']=True;self.assertEqual(self.evaluate(device_info=info)['reason'],'invalid_device_info_shape')
 def test_negative_code(self):self.assertEqual(self.evaluate(api_return_code=-1)['reason'],'invalid_device_info_shape')
 def test_bool_not_return_code(self):self.assertEqual(self.evaluate(api_return_code=False)['reason'],'invalid_device_info_shape')
 def test_error_must_not_expose_stale_struct(self):
  self.assertEqual(self.evaluate(api_return_code=0x80284012,api_return_hex='0x80284012',status='rejected',reason='tbs_api_error')['reason'],'invalid_device_info_shape')
 def test_prod_flag_forbidden(self):self.assertEqual(self.evaluate(production_use_allowed=True)['reason'],'invalid_device_info_shape')
 def test_ready_not_inferred(self):self.assertEqual(self.evaluate(tpm_ready='READY')['reason'],'invalid_device_info_shape')
 def test_counter_not_inferred(self):self.assertEqual(self.evaluate(nv_counter_support='VERIFIED')['reason'],'invalid_device_info_shape')
 def test_invalid_json(self):self.assertEqual(device.evaluate(b'{',NOW,7000)['reason'],'invalid_json')
 def test_duplicate_fields(self):
  raw=json.dumps(FIXTURE).replace('{','{"scope":"READ_ONLY_TBS_DEVICE_INFO",',1).encode();self.assertEqual(device.evaluate(raw,NOW,7000)['reason'],'invalid_json')
 def test_deep_json_rejected_before_decode(self):self.assertEqual(device.evaluate(b'{"x":'+b'['*1000+b'0'+b']'*1000+b'}',NOW,7000)['reason'],'invalid_json')
 def test_size_limit(self):self.assertEqual(device.evaluate(b' '*65537,NOW,7000)['reason'],'response_size_limit')
 def test_stale(self):
  raw=json.dumps(FIXTURE).encode();self.assertEqual(device.evaluate(raw,'1970-01-01T00:00:09.001Z',7000)['reason'],'stale_metadata')
 def test_future(self):self.assertEqual(self.evaluate(observed_at_utc='1970-01-01T00:00:09.001Z')['reason'],'future_timestamp')
 def test_invalid_timestamp(self):self.assertEqual(self.evaluate(observed_at_utc=None)['reason'],'invalid_timestamp')
 def test_transport_failure_no_retry(self):
  with patch.object(device.transport,'_run_process',return_value=(None,'helper_timeout')) as p:
   self.assertEqual(device.collect(7000)['reason'],'helper_timeout');p.assert_called_once()
 def test_bad_policy_no_launch(self):
  with patch.object(device.transport,'_run_process') as p:device.collect(-1);p.assert_not_called()
 def test_single_native_entrypoint_allowlist(self):
  s=device.HELPER.read_text();self.assertEqual(s.count('[DllImport('),1);self.assertIn('private static extern UInt32 Tbsi_GetDeviceInfo',s)
  self.assertIn('Marshal.SizeOf(typeof(Info))!=16',s);self.assertIn('info.structVersion=2',s);self.assertIn('Interlocked.CompareExchange',s)
  for forbidden in ['Tbsip_Submit_Command','NV_Read','NV_Increment','Get-Tpm','Initialize-Tpm','Clear-Tpm','Start-Service','Stop-Service','CreatePersistedKey','OwnerAuth']:self.assertNotIn(forbidden,s)
 def test_existing_helper_remains_metadata_only(self):
  s=device.transport.HELPER.read_text();self.assertNotIn('DllImport',s);self.assertIn('File.ReadAllBytes',s)
def run(output):
 if output.exists():raise RuntimeError('output_already_exists')
 isolation=block_network()
 with tempfile.TemporaryFile(mode='w+') as log:
  r=unittest.TextTestRunner(stream=log,verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(Cases));log.seek(0);details=log.read()
 if not r.wasSuccessful():print(details);raise RuntimeError('device_info_mock_tests_failed')
 with tempfile.TemporaryDirectory(prefix='rialo-tbs-device-info-test-') as folder:
  p=Path(folder)/'old.json';previous.run(p);old=json.loads(p.read_text())
 assert old['total_passed']==445 and old['total_failed']==0
 out={'assessment':'PARTIAL','scope':'OFFLINE_DEVICE_INFO_CONTRACT; native probe recorded separately','new_passed':r.testsRun,'new_failed':0,'existing_passed':445,'existing_failed':0,
      'total_passed':445+r.testsRun,'total_failed':0,'new_tests':unittest.defaultTestLoader.getTestCaseNames(Cases),'isolation':isolation,
      'production_use_allowed':False,'tpm_calls_in_offline_suite':0,'existing_result':old}
 output.write_text(json.dumps(out,ensure_ascii=False,indent=2)+'\n');print(json.dumps({k:out[k] for k in ['new_passed','existing_passed','total_passed','total_failed']}))
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
