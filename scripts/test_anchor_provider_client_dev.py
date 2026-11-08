#!/usr/bin/env python3
"""Provider Client dev-run tests + all previous629 under inherited seccomp."""
import argparse,copy,json,subprocess,sys,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
from phase7z_regression import block_network
import anchor_provider_client_dev as client
import test_object_provider_fixture as previous
ROOT=Path(__file__).resolve().parents[1]
FIXTURE=ROOT/'tests/fixtures/provider_client/s3-dev-read.json'
class Cases(unittest.TestCase):
 def setUp(self):self.f=json.loads(FIXTURE.read_text())
 def make(self):return client.DevRunClient(self.f)
 def blocked(self,op='preflight'):
  r=getattr(self.make(),op)();self.assertEqual(r['status'],'blocked');self.assertFalse(r['executed']);self.assertFalse(r['consumer_invoked']);self.assertFalse(r['production_use_allowed']);return r
 def writer(self):self.f['credential']['kind']='write';self.f['policy']['actions']=sorted(client.WRITE)
 def test_normal_preflight_readonly(self):self.assertEqual(self.make().preflight()['status'],'dev_run_validated')
 def test_normal_read(self):self.assertEqual(self.make().read_latest_anchor()['status'],'dev_run_validated')
 def test_missing_credential(self):self.f['credential']['state']='missing';self.blocked()
 def test_invalid_credential(self):self.f['credential']['state']='invalid';self.blocked()
 def test_expired_credential(self):self.f['credential']['state']='expired';self.blocked()
 def test_revoked_credential(self):self.f['credential']['state']='revoked';self.blocked()
 def test_admin_credential_denied(self):self.f['credential']['kind']='administrator';self.blocked()
 def test_credential_value_field_denied_without_echo(self):self.f['credential']['secret_value']='DO_NOT_ECHO_CANARY';r=self.blocked();self.assertNotIn('DO_NOT_ECHO_CANARY',json.dumps(r))
 def test_readonly_cannot_append(self):self.assertEqual(self.make().append_anchor('fixture-write')['status'],'blocked')
 def test_writer_append_dev_only(self):self.writer();r=self.make().append_anchor('fixture-write');self.assertEqual(r['status'],'dev_run_validated');self.assertFalse(r['executed']);self.assertFalse(r['ready_for_live'])
 def test_register_requires_bootstrap(self):self.writer();self.assertEqual(self.make().register_anchor('fixture-reg')['status'],'blocked')
 def test_register_dev_only(self):self.writer();self.f['policy']['bootstrap_approved']=True;self.assertEqual(self.make().register_anchor('fixture-reg')['status'],'dev_run_validated')
 def test_revoke_requires_logical_authorization(self):self.writer();self.assertEqual(self.make().revoke('fixture-revoke')['status'],'blocked')
 def test_revoke_is_append_not_delete(self):self.writer();self.f['policy']['can_revoke_anchor']=True;self.assertEqual(self.make().revoke('fixture-revoke')['status'],'dev_run_validated');self.assertNotIn('s3:DeleteObject',self.f['policy']['actions'])
 def test_duplicate_mutation_denied(self):self.writer();c=self.make();self.assertEqual(c.append_anchor('fixture-write')['status'],'dev_run_validated');self.assertEqual(c.append_anchor('fixture-write')['status'],'blocked')
 def test_delete_permission_denied(self):self.f['policy']['actions'].append('s3:DeleteObject');self.blocked()
 def test_version_delete_permission_denied(self):self.f['policy']['actions'].append('s3:DeleteObjectVersion');self.blocked()
 def test_wildcard_permission_denied(self):self.f['policy']['actions'].append('s3:*');self.blocked()
 def test_retention_change_permission_denied(self):self.f['policy']['actions'].append('s3:PutObjectRetention');self.blocked()
 def test_retention_shortening_denied(self):self.f['policy']['can_shorten_retention']=True;self.blocked()
 def test_unknown_retention_authority_denied(self):self.f['policy']['can_shorten_retention']=None;self.blocked()
 def test_lock_disabled(self):self.f['config']['lock_xml']=self.f['config']['lock_xml'].replace('Enabled','Disabled');self.blocked()
 def test_versioning_disabled(self):self.f['config']['versioning_xml']=self.f['config']['versioning_xml'].replace('Enabled','Suspended');self.blocked()
 def test_governance_denied(self):self.f['config']['lock_xml']=self.f['config']['lock_xml'].replace('COMPLIANCE','GOVERNANCE');self.blocked()
 def test_legal_hold_cannot_replace_compliance(self):self.f['config']['legal_hold_xml']=self.f['config']['legal_hold_xml'].replace('OFF','ON');self.f['config']['lock_xml']=self.f['config']['lock_xml'].replace('COMPLIANCE','GOVERNANCE');self.blocked()
 def test_retention_duration_mismatch(self):self.f['config']['approved_retention']['value']=31;self.blocked()
 def test_xml_external_entity_denied(self):self.f['config']['lock_xml']='<!DOCTYPE x [<!ENTITY e SYSTEM "file:///never-read">]><x>&e;</x>';self.blocked()
 def test_xml_depth_denied(self):self.f['config']['lock_xml']='<x>'*20+'</x>'*20;self.blocked()
 def test_missing_permission(self):self.f['policy']['actions']=[];self.blocked()
 def test_revision_mismatch(self):self.f['response']['revision']=0;self.blocked('read_latest_anchor')
 def test_digest_mismatch(self):self.f['response']['payload']='changed';self.blocked('read_latest_anchor')
 def test_version_mismatch(self):self.f['response']['headers']['x-amz-version-id']='fixture-v0';self.blocked('read_latest_anchor')
 def test_delete_marker_denied(self):self.f['response']['headers']['x-amz-delete-marker']='true';self.blocked('read_latest_anchor')
 def test_inventory_truncated(self):self.f['response']['versions_xml']=self.f['response']['versions_xml'].replace('false','true');self.blocked('read_latest_anchor')
 def test_old_latest_version_denied(self):self.f['response']['versions_xml']=self.f['response']['versions_xml'].replace('fixture-v1','fixture-v0');self.blocked('read_latest_anchor')
 def test_provider_timeout(self):self.f['response']['fault']='timeout';self.blocked('read_latest_anchor')
 def test_dns_failure(self):self.f['response']['fault']='dns';self.blocked('read_latest_anchor')
 def test_partial_success(self):self.f['response']['fault']='partial_success';self.blocked('read_latest_anchor')
 def test_http_errors(self):
  for status in [403,404,409,429,500,503]:
   with self.subTest(status=status):self.f['response']['status']=status;self.blocked('read_latest_anchor')
 def test_stale_response(self):self.f['response']['observed_at_utc']='2026-11-08T00:00:00Z';self.blocked('read_latest_anchor')
 def test_future_response(self):self.f['response']['observed_at_utc']='2026-11-08T00:00:11Z';self.blocked('read_latest_anchor')
 def test_replayed_request_id(self):self.f['response']['request_id']='fixture-old';self.blocked('read_latest_anchor')
 def test_missing_audit(self):del self.f['response']['audit'];self.blocked('read_latest_anchor')
 def test_audit_mismatch(self):self.f['response']['audit']['digest']='x';self.blocked('read_latest_anchor')
 def test_connect_timeout(self):self.f['response']['connect_ms']=3001;self.blocked('read_latest_anchor')
 def test_read_timeout(self):self.f['response']['read_ms']=3001;self.blocked('read_latest_anchor')
 def test_redirect_denied(self):self.f['response']['redirected']=True;self.blocked('read_latest_anchor')
 def test_retry_denied(self):self.f['response']['retries']=1;self.blocked('read_latest_anchor')
 def test_origin_unknown(self):self.f['response']['origin_verified']=False;self.blocked('read_latest_anchor')
 def test_auxiliary_interfaces(self):
  for name in ['verify_version_revision','verify_expected_digest','audit_metadata','health_check']:
   self.assertEqual(getattr(self.make(),name)()['status'],'dev_run_validated')
 def test_no_environment_discovery(self):
  # Deliberately do not inspect or populate real environment variables.
  with patch('os.getenv',side_effect=AssertionError('env forbidden')):
   self.assertEqual(self.make().preflight()['status'],'dev_run_validated')
 def test_duplicate_json_rejected(self):
  with self.assertRaises(client.Rejected):client.parse_json(b'{"x":1,"x":2}')
 def test_cli_devrun_no_secret_output(self):
  r=subprocess.run([sys.executable,str(ROOT/'scripts/anchor_provider_client_dev.py'),'--fixture',str(FIXTURE),'--dev-run','--operation','read_latest_anchor'],capture_output=True,text=True,timeout=10)
  self.assertEqual(r.returncode,0);out=json.loads(r.stdout);self.assertFalse(out['executed']);self.assertEqual(out['network_requests'],0)
 def test_cli_missing_credential_safe(self):
  self.f['credential']['state']='missing'
  with tempfile.TemporaryDirectory(prefix='rialo-client-fixture-') as d:
   p=Path(d)/'input.json';p.write_text(json.dumps(self.f));r=subprocess.run([sys.executable,str(ROOT/'scripts/anchor_provider_client_dev.py'),'--fixture',str(p),'--dev-run'],capture_output=True,text=True,timeout=10)
  self.assertEqual(r.returncode,2);self.assertEqual(json.loads(r.stdout)['reason'],'credential_missing')
 def test_fixture_file_unchanged(self):
  before=FIXTURE.read_bytes();self.make().preflight();self.assertEqual(FIXTURE.read_bytes(),before)

 def test_audit_interface_returns_only_validated_metadata(self):
  r=self.make().audit_metadata();self.assertEqual(r['audit_metadata'],self.f['response']['audit']);self.assertNotIn('payload',r);self.assertNotIn('credential',r)
 def test_append_intent_requires_conditional_create(self):
  self.writer();r=self.make().append_anchor('fixture-write');self.assertIs(r['planned_write']['if_none_match_required'],True);self.assertFalse(r['planned_write']['delete_allowed'])
 def test_readonly_write_permission_inconsistent(self):self.f['policy']['actions'].append('s3:PutObject');self.blocked()

def run(output):
 if output.exists():raise RuntimeError('output_already_exists')
 isolation=block_network()
 with tempfile.TemporaryFile(mode='w+') as log:
  result=unittest.TextTestRunner(stream=log,verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(Cases));log.seek(0);details=log.read()
 if not result.wasSuccessful():print(details);raise RuntimeError('client_dev_tests_failed')
 with tempfile.TemporaryDirectory(prefix='rialo-client-regression-') as d:
  p=Path(d)/'old.json';previous.run(p);old=json.loads(p.read_text())
 assert old['total_passed']==629 and old['total_failed']==0
 out={'date':'2026-11-08','assessment':'PARTIAL','new_passed':result.testsRun,'new_failed':0,'new_skipped':len(result.skipped),'new_tests':unittest.defaultTestLoader.getTestCaseNames(Cases),
 'existing_passed':629,'existing_failed':0,'existing_skipped':6,'total_passed':629+result.testsRun,'total_failed':0,'isolation':isolation,'production_use_allowed':False,
 'ready_for_live':False,'credential_values_read':0,'network_communications':0,'consumer_invoked':False,'existing_result':old}
 output.write_text(json.dumps(out,indent=2)+'\n');print(json.dumps({k:out[k] for k in ['new_passed','new_failed','new_skipped','existing_passed','existing_failed','existing_skipped','total_passed']}))
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);run(p.parse_args().output)
