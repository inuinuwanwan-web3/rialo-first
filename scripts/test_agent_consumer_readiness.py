#!/usr/bin/env python3
"""Offline contract tests only. This mock is NOT a production Agent/consumer."""
from concurrent.futures import ThreadPoolExecutor
import copy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from phase7z_regression import block_network
import test_agent_observation_e2e as existing

ROOT = Path(__file__).resolve().parents[1]
NOW = existing.NOW
TARGET = existing.TARGET


def run(output):
    if output.exists():
        raise RuntimeError('output_already_exists')
    isolation = block_network()
    with tempfile.TemporaryDirectory(prefix='rialo-consumer-contract-') as d:
        d = Path(d)
        prior = d / 'existing-e2e.json'
        existing.run(prior)  # reuse actual CLI E2E16 and regression118, no new algorithm
        reused = json.loads(prior.read_text())
        exe = ROOT / 'target/debug/examples/cdk_agent_observation_gate'
        assert hashlib.sha256(exe.read_bytes()).hexdigest() == reused['gate_binary_sha256']
        data = (ROOT / 'tests/fixtures/observation_metadata/synthetic-1.json').read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        path = d / 'snapshot.json'
        path.write_bytes(data)
        results = []

        def gate(raw, now=NOW):
            r = subprocess.run([str(exe), '--now', now, '--max-age-ms', '7000',
                                '--target', TARGET], input=raw, capture_output=True, timeout=10)
            return json.loads(r.stdout), r.returncode

        def decide(raw, expected, now=NOW):
            # Explicit external trust/policy parameters; never derive trust from input.
            if expected is None:
                return {'latest_used': False, 'reason': 'unknown_source'}
            if hashlib.sha256(raw).hexdigest() != expected:
                return {'latest_used': False, 'reason': 'trusted_digest_mismatch'}
            try:
                envelope, exit_code = gate(raw, now)
                return existing.mock_consumer(envelope, exit_code, raw, expected)
            except (ValueError, OSError, subprocess.TimeoutExpired, AssertionError):
                return {'latest_used': False, 'reason': 'gate_failed'}

        def record(name, assertion):
            assert assertion, name
            results.append({'case': name, 'result': 'PASS'})

        record('unknown_source_denied_by_mock_contract', not decide(data, None)['latest_used'])
        record('declared_source_is_not_authentication', gate(data)[0]['source_trust_verified'] is False)
        fresh, rc = gate(data)
        later = '1970-01-01T00:00:09.001Z'
        # Expose, do not conceal, the existing mock's limitation: cached envelope
        # has no independent wall clock, so it still accepts same bytes later.
        cached = existing.mock_consumer(fresh, rc, data, digest)
        record('cached_envelope_bypass_gap_demonstrated', cached['latest_used'] is True)
        record('per_decision_reevaluation_denies_expiry', not decide(data, digest, later)['latest_used'])
        # Partial JSON with a separately established expected snapshot hash is denied.
        path.write_bytes(data[:len(data)//2])
        partial = path.read_bytes()
        record('mid_update_read_denied', not decide(partial, digest)['latest_used'])
        record('mid_update_invalid_json_gate_denied', gate(partial)[1] == 2)
        replacement = d / 'replacement.json'
        changed = json.loads(data); changed['context']['slot'] = 999
        replacement.write_text(json.dumps(changed))
        replacement.replace(path)  # own temp files only; never live storage
        record('replaced_snapshot_old_trust_denied', not decide(path.read_bytes(), digest)['latest_used'])
        path.write_bytes(data)
        def one(i):
            expected_fresh = i % 2 == 0
            result = decide(path.read_bytes(), digest, NOW if expected_fresh else later)
            return result['latest_used'] is expected_fresh
        with ThreadPoolExecutor(max_workers=4) as pool:
            concurrent = list(pool.map(one, range(8)))
        record('eight_concurrent_immutable_reads_isolated', all(concurrent))
        # New CLI process after prior decision; no persisted admission reused.
        record('restart_reevaluates_expired_observation', not decide(data, digest, later)['latest_used'])
        # Invalid response is refused by the mock's declared contract.
        record('nonzero_gate_exit_denied', not existing.mock_consumer(fresh, 1, data, digest)['latest_used'])
        record('missing_latest_view_denied', not existing.mock_consumer(
            dict(fresh, latest_observation=None), 0, data, digest)['latest_used'])
        record('fresh_absence_never_presence', decide(data, digest).get('report_status') == 'not_found'
               and decide(data, digest).get('account_existence_verified') is False)
        record('original_fixture_unchanged', hashlib.sha256(
            (ROOT/'tests/fixtures/observation_metadata/synthetic-1.json').read_bytes()).hexdigest() == digest)
        result = {'assessment': 'PARTIAL', 'scope': 'readiness audit and offline mock contracts only',
                  'isolation': isolation, 'new_contract_passed': len(results), 'new_contract_failed': 0,
                  'cases': results, 'reused_e2e_passed': reused['e2e_passed'],
                  'regression_passed': reused['regression_passed'], 'all_failed': 0,
                  'known_gaps': ['No production Rialo Agent consumer identified in inspected paths.',
                                 'Core gate alone accepts declared source; trusted source registry missing.',
                                 'Cached Admission/same-bytes fresh envelope can outlive validity; no clock inside accessor.',
                                 'Mock external digest is injected, not a production trust store.',
                                 'Temp partial/rename and parallel immutable reads do not qualify live writer protocols or long-running recovery.'],
                  'new_rpc_http': 0, 'production_services_changed': 0}
        with output.open('x') as f:
            json.dump(result, f, ensure_ascii=False, indent=2)
            f.write('\n')
        print(json.dumps({'new_contract_passed': len(results), 'existing_e2e_passed': reused['e2e_passed'],
                          'regression_passed': reused['regression_passed'], 'failures': 0}))


if __name__ == '__main__':
    import argparse
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--output', required=True, type=Path)
    run(p.parse_args().output)
