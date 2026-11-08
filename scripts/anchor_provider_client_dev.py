#!/usr/bin/env python3
"""OFFLINE ONLY. No environment/credential discovery, AWS SDK, socket or execution backend.
S3-shaped XML/header fixtures normalize into a dev-run contract; no consumer is invoked.
"""
import argparse
import datetime as dt
import hashlib
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET

CAP=1048576
ENVIRONMENT_NAMES=('AWS_ACCESS_KEY_ID','AWS_SECRET_ACCESS_KEY','AWS_SESSION_TOKEN','AWS_REGION','AWS_ROLE_ARN')
READ={'s3:GetObjectVersion','s3:ListBucketVersions','s3:GetObjectRetention','s3:GetBucketObjectLockConfiguration','s3:GetBucketVersioning'}
WRITE=READ|{'s3:PutObject'}
FORBIDDEN={'s3:DeleteObject','s3:DeleteObjectVersion','s3:PutObjectRetention','s3:PutBucketPolicy','s3:PutBucketVersioning','s3:PutBucketObjectLockConfiguration','s3:BypassGovernanceRetention','s3:PutObjectLegalHold'}
class Rejected(Exception):pass

def reject(reason):raise Rejected(reason)
def shape(value,required,optional=()):
    if type(value) is not dict or not set(required)<=value.keys() or value.keys()-set(required)-set(optional):reject('invalid_fixture_schema')
def integer(v):return type(v) is int and v>=0
def timestamp(s):
    if type(s) is not str or not s.endswith('Z'):reject('invalid_timestamp')
    try:return dt.datetime.fromisoformat(s[:-1]+'+00:00')
    except ValueError:reject('invalid_timestamp')
def unique(pairs):
    out={}
    for k,v in pairs:
        if k in out:reject('duplicate_json_field')
        out[k]=v
    return out

def parse_json(raw):
    if len(raw)>CAP:reject('input_size_limit')
    try:return json.loads(raw,object_pairs_hook=unique,parse_constant=lambda _:reject('invalid_json'))
    except (ValueError,RecursionError):reject('invalid_json')
def xml(raw,rootname):
    if type(raw) is not str or len(raw.encode())>CAP:reject('invalid_xml')
    if '<!' in raw:reject('xml_declaration_or_entity_rejected')
    try:root=ET.fromstring(raw)
    except (ET.ParseError,RecursionError):reject('invalid_xml')
    allowed_ns='http://s3.amazonaws.com/doc/2006-03-01/'
    stack=[(root,0)];nodes=0
    while stack:
        node,depth=stack.pop();nodes+=1
        if nodes>1024 or depth>16 or node.attrib:reject('xml_complexity_or_attributes')
        if node.tag.startswith('{'+allowed_ns+'}'):node.tag=node.tag.split('}',1)[1]
        elif '{' in node.tag or ':' in node.tag:reject('unknown_xml_namespace')
        stack.extend((child,depth+1) for child in node)
    if root.tag!=rootname:reject('unexpected_xml_root')
    return root

def one(root,name):
    found=root.findall(name)
    if len(found)!=1:reject('missing_or_duplicate_xml_field')
    return found[0]
def leaf(root,name):
    node=one(root,name)
    if len(node) or node.text is None:reject('invalid_xml_value')
    return node.text

def classify_error(fault=None,status=200):
    if fault in ('timeout','dns','connection_reset','partial_success','no_response'):return fault
    if fault is not None:return 'unknown_provider_error'
    if type(status) is not int:return 'invalid_http_status'
    return {401:'authentication_failed',403:'permission_denied',404:'not_found',409:'conflict',429:'rate_limited'}.get(status,'provider_failure' if status!=200 else None)

class DevRunClient:
    """All identity/permission/config claims are synthetic harness assertions, NOT attestations."""
    def __init__(self,fixture):self.fixture=fixture;self.requests=set();self.last_revision=None
    def _base(self):
        f=self.fixture
        shape(f,['scope','production_use_allowed','credential','policy','config','expected'],['response'])
        if f['scope']!='OFFLINE_S3_CLIENT_FIXTURE' or f['production_use_allowed'] is not False:reject('offline_fixture_required')
        c=f['credential'];shape(c,['state','kind'])
        if c['state'] not in ('active','missing','invalid','expired','revoked'):reject('invalid_credential_state')
        if c['state']!='active':reject('credential_'+c['state'])
        if c['kind'] not in ('read_only','write'):reject('administrator_or_unknown_credential_rejected')
        p=f['policy'];shape(p,['actions','can_shorten_retention','bootstrap_approved','can_revoke_anchor'])
        if type(p['actions']) is not list or any(type(a) is not str for a in p['actions']) or len(set(p['actions']))!=len(p['actions']):reject('invalid_permission_assertion')
        if any('*' in a or a in FORBIDDEN or a.startswith('iam:') for a in p['actions']):reject('dangerous_permission_rejected')
        if set(p['actions'])-WRITE:reject('unknown_permission_rejected')
        if c['kind']=='read_only' and 's3:PutObject' in p['actions']:reject('credential_permission_mismatch')
        if p['can_shorten_retention'] is not False:reject('retention_shortening_or_unknown_rejected')
        if type(p['bootstrap_approved']) is not bool or type(p['can_revoke_anchor']) is not bool:reject('unknown_business_authorization')
        config=f['config'];shape(config,['versioning_xml','lock_xml','legal_hold_xml','approved_retention'])
        version=xml(config['versioning_xml'],'VersioningConfiguration')
        if any(c.tag not in ('Status','MFADelete') for c in version) or leaf(version,'Status')!='Enabled':reject('versioning_not_enabled')
        lock=xml(config['lock_xml'],'ObjectLockConfiguration')
        if {c.tag for c in lock}!={'ObjectLockEnabled','Rule'} or leaf(lock,'ObjectLockEnabled')!='Enabled':reject('object_lock_not_enabled')
        rule=one(lock,'Rule')
        if [c.tag for c in rule]!=['DefaultRetention']:reject('unknown_retention_rule')
        retention=one(rule,'DefaultRetention')
        if leaf(retention,'Mode')!='COMPLIANCE':reject('compliance_required')
        units=[c for c in retention if c.tag in ('Days','Years')]
        if len(units)!=1 or len(retention)!=2 or not (units[0].text or '').isdigit() or int(units[0].text)<=0:reject('invalid_retention_duration')
        expected=config['approved_retention'];shape(expected,['unit','value'])
        if type(expected['value']) is not int or expected['unit']!=units[0].tag or expected['value']!=int(units[0].text):reject('retention_not_approved')
        hold=xml(config['legal_hold_xml'],'LegalHold')
        if len(hold)!=1 or leaf(hold,'Status') not in ('ON','OFF'):reject('invalid_legal_hold')
        e=f['expected'];shape(e,['version_id','revision','digest','request_id','now_utc','max_age_seconds'])
        if not integer(e['revision']) or not integer(e['max_age_seconds']) or e['max_age_seconds']==0:reject('invalid_expected_binding')
        if type(e['digest']) is not str or re.fullmatch('[0-9a-f]{64}',e['digest']) is None:reject('invalid_expected_digest')
        for k in ('version_id','request_id'):
            if type(e[k]) is not str or re.fullmatch('fixture-[A-Za-z0-9_-]{1,56}',e[k]) is None:reject('synthetic_identifier_required')
        timestamp(e['now_utc'])
        return c,p,e
    def _response(self):
        _,_,expected=self._base();r=self.fixture.get('response')
        if r is None:reject('no_response')
        shape(r,['fault','status','origin_verified','elapsed_ms','connect_ms','read_ms','attempts','retries','redirected','headers','versions_xml','payload','revision','request_id','observed_at_utc','audit'])
        error=classify_error(r['fault'],r['status'])
        if error:reject(error)
        if r['origin_verified'] is not True:reject('unverified_fixture_origin')
        for key in ('elapsed_ms','connect_ms','read_ms','attempts','retries'):
            if not integer(r[key]):reject('invalid_transport_metadata')
        if r['elapsed_ms']>10000 or r['connect_ms']>3000 or r['read_ms']>3000:reject('timeout')
        if r['attempts']<1 or r['attempts']>4 or r['retries']!=0 or r['redirected'] is not False:reject('retry_redirect_or_budget_rejected')
        if r['revision']!=expected['revision'] or type(r['revision']) is not int:reject('revision_mismatch')
        if self.last_revision is not None and r['revision']<self.last_revision:reject('stale_client_revision')
        if r['request_id']!=expected['request_id']:reject('request_id_mismatch')
        age=(timestamp(expected['now_utc'])-timestamp(r['observed_at_utc'])).total_seconds()
        if age<0 or age>expected['max_age_seconds']:reject('stale_or_future_response')
        headers=r['headers'];shape(headers,['x-amz-version-id','x-amz-delete-marker','x-amz-object-lock-mode','x-amz-object-lock-retain-until-date','x-amz-request-id'])
        if headers['x-amz-version-id']!=expected['version_id'] or headers['x-amz-delete-marker']!='false':reject('version_or_delete_marker_rejected')
        if headers['x-amz-object-lock-mode']!='COMPLIANCE' or timestamp(headers['x-amz-object-lock-retain-until-date'])<=timestamp(expected['now_utc']):reject('retention_not_valid')
        if type(headers['x-amz-request-id']) is not str or re.fullmatch('fixture-[A-Za-z0-9_-]{1,56}',headers['x-amz-request-id']) is None:reject('missing_response_id')
        listing=xml(r['versions_xml'],'ListVersionsResult')
        if leaf(listing,'IsTruncated')!='false':reject('incomplete_version_inventory')
        latest=[];ids=[]
        for v in listing:
            if v.tag=='IsTruncated':continue
            if v.tag not in ('Version','DeleteMarker'):reject('unknown_version_inventory_field')
            vid=leaf(v,'VersionId');flag=leaf(v,'IsLatest')
            if flag not in ('true','false') or vid in ids:reject('invalid_version_inventory')
            ids.append(vid)
            if flag=='true':latest.append((v.tag,vid))
        if latest!=[('Version',expected['version_id'])]:reject('latest_version_not_verified')
        if type(r['payload']) is not str or len(r['payload'].encode())>CAP:reject('invalid_response_payload')
        if hashlib.sha256(r['payload'].encode()).hexdigest()!=expected['digest']:reject('digest_mismatch')
        audit=r['audit'];shape(audit,['request_id','response_id','version_id','revision','digest'])
        if audit!={'request_id':r['request_id'],'response_id':headers['x-amz-request-id'],'version_id':expected['version_id'],'revision':expected['revision'],'digest':expected['digest']}:reject('audit_mismatch')
        self.last_revision=r['revision']
        return r
    def _result(self,operation,check):
        try:
            checked=check()
            out={'status':'dev_run_validated','operation':operation,'reason':'fixture_contract_matched','executed':False,'network_requests':0,'consumer_invoked':False,'production_use_allowed':False,'real_provider_authentication':'UNVERIFIED','ready_for_live':False}
            if isinstance(checked,dict) and 'audit' in checked:
                out['audit_metadata']=dict(checked['audit'])
                out['observed_at_utc']=checked['observed_at_utc']
            if isinstance(checked,dict) and 'planned_write' in checked:out['planned_write']=checked['planned_write']
            return out
        except (Rejected,TypeError,KeyError,ValueError,OverflowError,RecursionError) as exc:
            reason=str(exc) if isinstance(exc,Rejected) else 'invalid_fixture_schema'
            return {'status':'blocked','operation':operation,'reason':reason,'executed':False,'network_requests':0,'consumer_invoked':False,'production_use_allowed':False,'ready_for_live':False}
    def preflight(self):
        def check():
            _,p,_=self._base()
            if not {'s3:GetBucketObjectLockConfiguration','s3:GetBucketVersioning'}<=set(p['actions']):reject('preflight_permission_missing')
        return self._result('preflight',check)
    def _read(self):
        _,p,_=self._base()
        if not READ<=set(p['actions']):reject('read_permission_missing')
        return self._response()
    def read_latest_anchor(self):return self._result('read_latest_anchor',self._read)
    def verify_version_revision(self):return self._result('verify_version_revision',self._read)
    def verify_expected_digest(self):return self._result('verify_expected_digest',self._read)
    def audit_metadata(self):return self._result('audit_metadata',self._read)
    def health_check(self):return self._result('health_check',self._read)
    def _write(self,operation,request_id):
        c,p,_=self._base()
        if c['kind']!='write' or not WRITE<=set(p['actions']):reject('write_permission_missing')
        if operation=='register_anchor' and not p['bootstrap_approved']:reject('bootstrap_not_approved')
        if operation=='revoke' and not p['can_revoke_anchor']:reject('anchor_revocation_not_authorized')
        self._response()
        if type(request_id) is not str or re.fullmatch('fixture-[A-Za-z0-9_-]{1,56}',request_id) is None:reject('synthetic_request_id_required')
        if request_id in self.requests:reject('duplicate_request_reconcile_required')
        self.requests.add(request_id)  # simulation ledger only: real commit is never performed
        return {'planned_write':{'logical_operation':operation,'request_id':request_id,'if_none_match_required':True,'delete_allowed':False,'retention_shortening_allowed':False,'effect':'NO_EXECUTION'}}
    def register_anchor(self,request_id):return self._result('register_anchor',lambda:self._write('register_anchor',request_id))
    def append_anchor(self,request_id):return self._result('append_anchor',lambda:self._write('append_anchor',request_id))
    def revoke(self,request_id):return self._result('revoke',lambda:self._write('revoke',request_id))

def main():
    p=argparse.ArgumentParser();p.add_argument('--fixture',type=Path,required=True);p.add_argument('--dev-run',action='store_true',required=True)
    p.add_argument('--operation',choices=('preflight','read_latest_anchor','verify_version_revision','verify_expected_digest','audit_metadata','health_check','register_anchor','append_anchor','revoke'),default='preflight');p.add_argument('--request-id',default='fixture-plan')
    a=p.parse_args()
    try:
        with a.fixture.open('rb') as f:raw=f.read(CAP+1)
        client=DevRunClient(parse_json(raw));method=getattr(client,a.operation);result=method(a.request_id) if a.operation in ('register_anchor','append_anchor','revoke') else method()
    except (OSError,Rejected,ValueError,TypeError):result={'status':'blocked','reason':'fixture_input_rejected','executed':False,'network_requests':0,'consumer_invoked':False,'production_use_allowed':False,'ready_for_live':False}
    print(json.dumps(result));return 0 if result['status']=='dev_run_validated' else 2
if __name__=='__main__':raise SystemExit(main())
