#!/usr/bin/env python3
"""Offline saved-report -> real gate CLI -> mock latest-only Agent checks.
No production Agent or RPC. Synthetic fixture threshold only; not an operational SLO.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from phase7z_regression import block_network

ROOT = Path(__file__).resolve().parents[1]
TARGET = '11111111111111111111111111111111'
NOW = '1970-01-01T00:00:09.000Z'


def mock_consumer(envelope, exit_code, source_bytes, trusted_digest):
    """Test-only consumer. Trusted digest is external to report, never taken from it.
    Hash equality demonstrates change detection, not provenance authentication.
    """
    if hashlib.sha256(source_bytes).hexdigest() != trusted_digest:
        return {'latest_used': False, 'reason': 'trusted_digest_mismatch'}
    if exit_code != 0 or envelope.get('decision') != 'allow_latest_by_freshness' or envelope.get('freshness') != 'fresh':
        return {'latest_used': False, 'reason': envelope.get('reason', 'invalid_gate_result')}
    if envelope.get('source_report_sha256') != trusted_digest:
        return {'latest_used': False, 'reason': 'gate_digest_mismatch'}
    view = envelope.get('latest_observation')
    if not isinstance(view, dict):
        return {'latest_used': False, 'reason': 'missing_latest_view'}
    # Absence remains absence. No action, account existence or transaction success inferred.
    assert all(envelope.get(k) is False for k in (
        'account_existence_verified', 'transaction_success_verified',
        'action_authorized', 'source_trust_verified'))
    return {'latest_used': True, 'report_status': view['report_status'],
            'account_existence_verified': False, 'action_authorized': False}


def run(output):
    if output.exists():
        raise RuntimeError('output_already_exists')
    isolation = block_network()  # inherited by compiler, CLI and regression children
    build = subprocess.run(['cargo', 'build', '--offline', '--locked', '--example',
                            'cdk_agent_observation_gate', '--message-format=json'],
                           cwd=ROOT, capture_output=True, text=True, timeout=180)
    if build.returncode:
        raise RuntimeError('offline_build_failed')
    artifacts = [json.loads(l) for l in build.stdout.splitlines() if l.startswith('{')]
    binaries = [a['executable'] for a in artifacts if a.get('reason') == 'compiler-artifact'
                and a.get('target', {}).get('name') == 'cdk_agent_observation_gate'
                and a.get('executable')]
    if len(binaries) != 1:
        raise RuntimeError('gate_artifact_missing')
    fixture_path = ROOT / 'tests/fixtures/observation_metadata/synthetic-1.json'
    fixture_bytes = fixture_path.read_bytes()
    fixture = json.loads(fixture_bytes)
    cases = []

    def case(name, report, freshness, exit_code, use, now=NOW, target=TARGET,
             trusted=None, consumer_reason=None, cached=None):
        raw = report if isinstance(report, bytes) else json.dumps(report).encode()
        trusted = trusted or hashlib.sha256(raw).hexdigest()
        with tempfile.TemporaryDirectory(prefix='rialo-agent-e2e-') as directory:
            path = Path(directory) / 'observation.json'
            path.write_bytes(raw)  # explicit local saved observation, not live generation
            before = hashlib.sha256(path.read_bytes()).hexdigest()
            saved = path.read_bytes()
            process = subprocess.run([binaries[0], '--now', now, '--max-age-ms', '7000',
                                      '--target', target], input=saved, capture_output=True,
                                     cwd=ROOT, timeout=10)
            envelope = json.loads(process.stdout)
            assert process.returncode == exit_code, name
            assert envelope['freshness'] == freshness, name
            if freshness != 'fresh':
                assert envelope['decision'] == 'deny_latest' and envelope['latest_observation'] is None, name
            consumed = mock_consumer(cached or envelope, process.returncode, saved, trusted)
            assert consumed['latest_used'] is use, name
            if consumer_reason:
                assert consumed['reason'] == consumer_reason, name
            assert hashlib.sha256(path.read_bytes()).hexdigest() == before, name
            cases.append({'case': name, 'result': 'PASS', 'gate_exit': process.returncode,
                          'freshness': freshness, 'gate_reason': envelope['reason'],
                          'consumer': consumed, 'source_unchanged': True})
            return envelope

    fresh = case('fresh_recorded_absence', fixture_bytes, 'fresh', 0, True)
    assert fresh['latest_observation']['report_status'] == 'not_found'
    case('stale', fixture, 'stale', 3, False, now='1970-01-01T00:00:09.001Z')
    legacy = copy.deepcopy(fixture)
    for k in ('source', 'record_created_at_utc', 'observation_started_at_utc', 'observation_completed_at_utc'):
        legacy.pop(k)
    case('unknown_missing_metadata', legacy, 'unknown', 3, False)
    case('invalid_json', b'{broken', 'blocked', 2, False)
    missing = copy.deepcopy(fixture); missing.pop('timestamp_utc')
    case('missing_required_timestamp', missing, 'blocked', 2, False)
    missing_data = copy.deepcopy(fixture); missing_data.pop('data')
    case('missing_required_data', missing_data, 'blocked', 2, False)
    case('future_time', fixture, 'unknown', 3, False, now='1970-01-01T00:00:08.999Z')
    # Creation time remains <= now. Completion2s -> age6999/7000/7001ms.
    boundary = copy.deepcopy(fixture)
    boundary['record_created_at_utc'] = boundary['timestamp_utc'] = '1970-01-01T00:00:08.000Z'
    case('boundary_before', boundary, 'fresh', 0, True, now='1970-01-01T00:00:08.999Z')
    case('boundary_exact', boundary, 'fresh', 0, True)
    case('boundary_after', boundary, 'stale', 3, False, now='1970-01-01T00:00:09.001Z')
    case('target_mismatch', fixture, 'blocked', 2, False,
         target='FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6')
    tampered = copy.deepcopy(fixture); tampered['context']['slot'] = 999
    case('tampered_report_external_digest', tampered, 'fresh', 0, False,
         trusted=hashlib.sha256(json.dumps(fixture).encode()).hexdigest(),
         consumer_reason='trusted_digest_mismatch')
    case('cached_gate_for_other_bytes', tampered, 'fresh', 0, False,
         cached=fresh, consumer_reason='gate_digest_mismatch')
    malformed = copy.deepcopy(fixture); malformed['timestamp_utc'] = 'not-a-date'
    case('invalid_timestamp', malformed, 'blocked', 2, False)
    reversed_time = copy.deepcopy(fixture)
    reversed_time['observation_started_at_utc'] = '1970-01-01T00:00:03.000Z'
    case('reversed_observation_time', reversed_time, 'blocked', 2, False)
    failed = copy.deepcopy(fixture); failed.update(status='timeout', data=None, error={'code': 'timeout'})
    case('acquisition_failed', failed, 'unknown', 3, False)

    suites = ['agent_observation_gate', 'observation_freshness', 'account_readonly',
              'observation_metadata', 'offline_report_analysis', 'temporal_details']
    command = ['cargo', 'test', '--offline', '--locked']
    for suite in suites:
        command += ['--test', suite]
    regression = subprocess.run(command + ['--', '--test-threads=2'], cwd=ROOT,
                                capture_output=True, text=True, timeout=180)
    import re
    counts = re.findall(r'test result: ok\. (\d+) passed; (\d+) failed', regression.stdout)
    assert regression.returncode == 0 and len(counts) == len(suites)
    assert all(int(f) == 0 for _, f in counts)
    result = {'assessment': 'PASS', 'scope': 'offline real CLI plus mock Agent only',
              'isolation': isolation, 'e2e_passed': len(cases), 'e2e_failed': 0,
              'cases': cases, 'regression_passed': sum(int(n) for n, _ in counts),
              'regression_failed': 0, 'regression_suites': suites,
              'fixture_sha256': hashlib.sha256(fixture_bytes).hexdigest(),
              'threshold_ms': 7000, 'threshold_scope': 'explicit synthetic test value, not production policy',
              'source_fixture': str(fixture_path.relative_to(ROOT)),
              'gate_binary_sha256': hashlib.sha256(Path(binaries[0]).read_bytes()).hexdigest(),
              'new_rpc_http': 0, 'production_agent_connections': 0,
              'tamper_limit': 'Gate alone hashes supplied bytes and cannot authenticate origin. Mock external trusted digest detects changed bytes and mixed gate/input. External trust store is not implemented.',
              'cache_limit': 'Per-decision re-evaluation required; this harness does not prove a production Agent cannot bypass or cache the gate.'}
    with output.open('x') as f:
        json.dump(result, f, ensure_ascii=False, indent=2)
        f.write('\n')
    print(json.dumps({'e2e_passed': len(cases), 'regression_passed': result['regression_passed'],
                      'failed': 0, 'output': str(output)}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    run(args.output)
