#!/usr/bin/env python3
"""Classify native profile collection evidence with one stable taxonomy.

Identity and provenance differences are captured after structural validation.
The semantic pass then uses the payload's own identity values so a provenance
difference cannot mask an independent semantic error. Only a semantically valid,
well-shaped result with differing expected identity is provenance_mismatch.
"""

import argparse
import importlib.util
import json
import os
import pathlib
from typing import NamedTuple, Optional


FAILURE_PRIORITY = (
    "process_exit",
    "timeout",
    "marker_missing",
    "marker_reported",
    "copy",
    "malformed_json",
    "schema_mismatch",
    "provenance_mismatch",
)


class CollectorOutcome(NamedTuple):
    reason: str
    exit_code: int
    process_exit_status: Optional[int]


class ResultClassification(NamedTuple):
    json_parsed: bool
    schema_valid: bool
    provenance_valid: bool
    diagnostic: Optional[str]


class ResultExpectations(NamedTuple):
    run_id: str
    profile: str
    git_revision: str
    git_tree_state: str
    fixture_sha: str
    profile_harness_version: int
    ffi_abi_version: int
    build_configuration: str
    platform: str
    marker_run_id: str
    marker_profile: str
    marker_status: str
    marker_error_stage: str
    marker_path: str
    expected_marker_path: str


def _load_validator():
    path = pathlib.Path(__file__).with_name("validate-native-profile.py")
    spec = importlib.util.spec_from_file_location("pine_native_profile_validator", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"could not load native profile validator: {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _identity_failures(result, expected: ResultExpectations):
    error_stage = "none" if result["error"] is None else result["error"]["stage"]
    checks = {
        "run id": result["runId"] == expected.run_id == expected.marker_run_id,
        "profile": result["profile"] == expected.profile == expected.marker_profile,
        "status": result["status"] == expected.marker_status,
        "error stage": error_stage == expected.marker_error_stage,
        "marker path": expected.marker_path == expected.expected_marker_path,
        "git revision": result["build"]["gitRevision"] == expected.git_revision,
        "git tree state": result["build"]["gitTreeState"] == expected.git_tree_state,
        "fixture digest": result["fixture"]["utf8Sha256"] == expected.fixture_sha,
        "harness version": (
            result["build"]["profileHarnessVersion"] == expected.profile_harness_version
        ),
        "ABI version": result["build"]["ffiAbiVersion"] == expected.ffi_abi_version,
        "build configuration": (
            result["build"]["buildConfiguration"] == expected.build_configuration
        ),
        "platform": result["platform"]["name"] == expected.platform,
    }
    return [name for name, valid in checks.items() if not valid]


def inspect_result(
    result_path: pathlib.Path,
    schema_path: pathlib.Path,
    expectations: ResultExpectations,
) -> ResultClassification:
    validator = _load_validator()
    try:
        result = validator.load_json(pathlib.Path(result_path))
    except (OSError, ValueError, OverflowError, json.JSONDecodeError) as error:
        return ResultClassification(False, False, False, str(error))

    try:
        schema = validator.load_json(pathlib.Path(schema_path))
        validator.validate_schema(result, schema)
    except (OSError, ValueError, OverflowError, json.JSONDecodeError) as error:
        return ResultClassification(True, False, False, str(error))

    failures = _identity_failures(result, expectations)
    payload_profile = result["profile"] or expectations.profile
    payload_fixture_sha = result["fixture"]["utf8Sha256"] or expectations.fixture_sha
    payload_abi = result["build"]["ffiAbiVersion"]
    try:
        validator.validate_semantics(
            result,
            payload_profile,
            payload_fixture_sha,
            payload_abi,
        )
    except (ValueError, OverflowError) as error:
        return ResultClassification(True, False, True, str(error))
    if failures:
        return ResultClassification(
            True,
            True,
            False,
            "identity/provenance mismatch: " + ", ".join(failures),
        )
    return ResultClassification(True, True, True, None)


def select_outcome(
    *,
    process_exit_status: Optional[int],
    timed_out: bool,
    marker_present: bool,
    marker_status: str,
    copy_succeeded: bool,
    json_parsed: bool,
    schema_valid: bool,
    provenance_valid: bool,
) -> CollectorOutcome:
    if process_exit_status is not None:
        return CollectorOutcome(
            "process_exit",
            process_exit_status if process_exit_status != 0 else 1,
            process_exit_status,
        )
    if timed_out:
        return CollectorOutcome("timeout", 1, None)
    if not marker_present:
        return CollectorOutcome("marker_missing", 1, None)
    if marker_status == "failed":
        return CollectorOutcome("marker_reported", 1, None)
    if not copy_succeeded:
        return CollectorOutcome("copy", 1, None)
    if not json_parsed:
        return CollectorOutcome("malformed_json", 1, None)
    if not schema_valid:
        return CollectorOutcome("schema_mismatch", 1, None)
    if not provenance_valid:
        return CollectorOutcome("provenance_mismatch", 1, None)
    return CollectorOutcome("success", 0, None)


def parse_bool(value: str) -> bool:
    if value not in ("0", "1"):
        raise argparse.ArgumentTypeError("expected 0 or 1")
    return value == "1"


def _add_result_arguments(parser):
    parser.add_argument("--result", type=pathlib.Path)
    parser.add_argument("--schema", type=pathlib.Path)
    parser.add_argument("--expected-run-id")
    parser.add_argument("--expected-profile", choices=("scroll", "accessibility"))
    parser.add_argument("--expected-git-revision")
    parser.add_argument("--expected-git-tree-state")
    parser.add_argument("--expected-fixture-sha")
    parser.add_argument("--expected-profile-harness-version", type=int)
    parser.add_argument("--expected-ffi-abi-version", type=int)
    parser.add_argument("--expected-build-configuration")
    parser.add_argument("--expected-platform", choices=("ios", "android"))
    parser.add_argument("--marker-run-id")
    parser.add_argument("--marker-profile")
    parser.add_argument("--marker-error-stage")
    parser.add_argument("--marker-path")
    parser.add_argument("--expected-marker-path")


def _result_expectations(args):
    names = (
        "expected_run_id",
        "expected_profile",
        "expected_git_revision",
        "expected_git_tree_state",
        "expected_fixture_sha",
        "expected_profile_harness_version",
        "expected_ffi_abi_version",
        "expected_build_configuration",
        "expected_platform",
        "marker_run_id",
        "marker_profile",
        "marker_error_stage",
        "marker_path",
        "expected_marker_path",
    )
    missing = [name.replace("_", "-") for name in names if getattr(args, name) is None]
    if args.schema is None:
        missing.append("schema")
    if missing:
        raise ValueError("result classification requires: " + ", ".join(missing))
    return ResultExpectations(
        run_id=args.expected_run_id,
        profile=args.expected_profile,
        git_revision=args.expected_git_revision,
        git_tree_state=args.expected_git_tree_state,
        fixture_sha=args.expected_fixture_sha,
        profile_harness_version=args.expected_profile_harness_version,
        ffi_abi_version=args.expected_ffi_abi_version,
        build_configuration=args.expected_build_configuration,
        platform=args.expected_platform,
        marker_run_id=args.marker_run_id,
        marker_profile=args.marker_profile,
        marker_status=args.marker_status,
        marker_error_stage=args.marker_error_stage,
        marker_path=args.marker_path,
        expected_marker_path=args.expected_marker_path,
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    process_status = os.environ.get("PINE_NATIVE_PROFILE_PROCESS_EXIT_STATUS")
    parser.add_argument(
        "--process-exit-status",
        type=int,
        default=int(process_status) if process_status else None,
    )
    parser.add_argument("--timed-out", type=parse_bool, required=True)
    parser.add_argument("--marker-present", type=parse_bool, required=True)
    parser.add_argument("--marker-status", choices=("passed", "failed", "missing"), required=True)
    parser.add_argument("--copy-succeeded", type=parse_bool, required=True)
    _add_result_arguments(parser)
    args = parser.parse_args()

    classification = ResultClassification(False, False, False, "result is not available")
    if args.copy_succeeded and args.result is not None:
        try:
            expectations = _result_expectations(args)
        except ValueError as error:
            parser.error(str(error))
        classification = inspect_result(args.result, args.schema, expectations)

    outcome = select_outcome(
        process_exit_status=args.process_exit_status,
        timed_out=args.timed_out,
        marker_present=args.marker_present,
        marker_status=args.marker_status,
        copy_succeeded=args.copy_succeeded,
        json_parsed=classification.json_parsed,
        schema_valid=classification.schema_valid,
        provenance_valid=classification.provenance_valid,
    )
    print(json.dumps({
        "reason": outcome.reason,
        "exitCode": outcome.exit_code,
        "processExitStatus": outcome.process_exit_status,
        "result": {
            "jsonParsed": classification.json_parsed,
            "schemaValid": classification.schema_valid,
            "provenanceValid": classification.provenance_valid,
            "diagnostic": classification.diagnostic,
        },
    }, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
