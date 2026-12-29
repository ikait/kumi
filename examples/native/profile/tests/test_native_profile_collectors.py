import contextlib
import importlib.util
import io
import json
import os
import pathlib
import platform
import subprocess
import tempfile
import unittest
from unittest import mock


ROOT = pathlib.Path(__file__).resolve().parents[4]
COLLECTOR_MODULE = ROOT / "scripts" / "native_profile_collector.py"
SOURCE_CHECKER = ROOT / "scripts" / "check-native-profile-source-contract.py"
PARITY_CHECKER = ROOT / "scripts" / "check-native-profile-parity.sh"
PARITY_IO_MODULE = ROOT / "scripts" / "native_profile_parity_io.py"
PARITY_PLATFORM_MODULE = ROOT / "scripts" / "native_profile_parity_platform.py"
ANDROID_RUNNER_MATRIX = ROOT / "scripts" / "test-android-native-profile-runner.sh"


def load_collector_module():
    spec = importlib.util.spec_from_file_location("native_profile_collector", COLLECTOR_MODULE)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class CollectorOutcomeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.collector = load_collector_module()
        cls.passing_fixture = json.loads(
            (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        )

    def outcome(self, **overrides):
        values = {
            "process_exit_status": None,
            "timed_out": False,
            "marker_present": True,
            "marker_status": "passed",
            "copy_succeeded": True,
            "json_parsed": True,
            "schema_valid": True,
            "provenance_valid": True,
        }
        values.update(overrides)
        return self.collector.select_outcome(**values)

    def test_documented_priority_is_explicit(self):
        self.assertEqual(
            self.collector.FAILURE_PRIORITY,
            (
                "process_exit",
                "timeout",
                "marker_missing",
                "marker_reported",
                "copy",
                "malformed_json",
                "schema_mismatch",
                "provenance_mismatch",
            ),
        )

    def test_nonzero_process_exit_has_highest_priority_and_preserves_status(self):
        outcome = self.outcome(
            process_exit_status=23,
            timed_out=True,
            marker_present=False,
            copy_succeeded=False,
            json_parsed=False,
            schema_valid=False,
            provenance_valid=False,
        )
        self.assertEqual((outcome.reason, outcome.process_exit_status, outcome.exit_code), ("process_exit", 23, 23))

    def test_timeout_precedes_missing_marker(self):
        outcome = self.outcome(timed_out=True, marker_present=False)
        self.assertEqual(outcome.reason, "timeout")

    def test_missing_marker_precedes_downstream_failures(self):
        outcome = self.outcome(
            marker_present=False,
            copy_succeeded=False,
            json_parsed=False,
            schema_valid=False,
            provenance_valid=False,
        )
        self.assertEqual(outcome.reason, "marker_missing")

    def test_failed_marker_precedes_copy_and_result_failures(self):
        outcome = self.outcome(
            marker_status="failed",
            copy_succeeded=False,
            json_parsed=False,
            schema_valid=False,
            provenance_valid=False,
        )
        self.assertEqual(outcome.reason, "marker_reported")

    def test_copy_failure_precedes_result_failures(self):
        outcome = self.outcome(
            copy_succeeded=False,
            json_parsed=False,
            schema_valid=False,
            provenance_valid=False,
        )
        self.assertEqual(outcome.reason, "copy")

    def test_malformed_json_precedes_schema_and_provenance(self):
        outcome = self.outcome(json_parsed=False, schema_valid=False, provenance_valid=False)
        self.assertEqual(outcome.reason, "malformed_json")

    def test_schema_mismatch_precedes_provenance(self):
        outcome = self.outcome(schema_valid=False, provenance_valid=False)
        self.assertEqual(outcome.reason, "schema_mismatch")

    def test_provenance_mismatch_is_last_failure(self):
        self.assertEqual(self.outcome(provenance_valid=False).reason, "provenance_mismatch")

    def test_success_marker_does_not_override_invalid_json(self):
        outcome = self.outcome(marker_status="passed", json_parsed=False, schema_valid=False)
        self.assertEqual(outcome.reason, "malformed_json")

    def test_success_requires_every_collector_stage(self):
        self.assertEqual(self.outcome().reason, "success")

    def classify_fixture(self, payload, expected_fixture_sha=None):
        with tempfile.TemporaryDirectory(prefix="pine-profile-collector-fixture-") as directory:
            path = pathlib.Path(directory) / "result.json"
            path.write_text(payload, encoding="utf-8")
            fixture = self.passing_fixture
            expectations = self.collector.ResultExpectations(
                run_id=fixture["runId"],
                profile="scroll",
                git_revision=fixture["build"]["gitRevision"],
                git_tree_state=fixture["build"]["gitTreeState"],
                fixture_sha=expected_fixture_sha or fixture["fixture"]["utf8Sha256"],
                profile_harness_version=1,
                ffi_abi_version=11,
                build_configuration="Profile",
                platform="ios",
                marker_run_id=fixture["runId"],
                marker_profile="scroll",
                marker_status="passed",
                marker_error_stage="none",
                marker_path="Documents/pine-profile-result.json",
                expected_marker_path="Documents/pine-profile-result.json",
            )
            classification = self.collector.inspect_result(
                path,
                ROOT / "examples/native/profile/schema/native-profile-v1.schema.json",
                expectations,
            )
            return self.outcome(
                json_parsed=classification.json_parsed,
                schema_valid=classification.schema_valid,
                provenance_valid=classification.provenance_valid,
            )

    def test_malformed_fixture_maps_to_malformed_json(self):
        self.assertEqual(self.classify_fixture("{malformed").reason, "malformed_json")

    def test_non_standard_nan_maps_to_malformed_json(self):
        payload = (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        payload = payload.replace('"scrollSpeedLogicalPxPerSecond": 600.0', '"scrollSpeedLogicalPxPerSecond": NaN')
        self.assertEqual(self.classify_fixture(payload).reason, "malformed_json")

    def test_duplicate_keys_map_to_malformed_json(self):
        payload = (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        mutations = {
            "status": payload.replace('"status": "passed",', '"status": "failed",\n  "status": "passed",', 1),
            "provenance": payload.replace(
                '"utf8Sha256": "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4"',
                '"utf8Sha256": "' + "0" * 64 + '",\n    "utf8Sha256": "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4"',
                1,
            ),
            "nested": payload.replace(
                '"buildConfiguration": "Profile",',
                '"buildConfiguration": "Debug",\n    "buildConfiguration": "Profile",',
                1,
            ),
        }
        for name, mutated in mutations.items():
            with self.subTest(name=name):
                self.assertEqual(self.classify_fixture(mutated).reason, "malformed_json")

    def test_structurally_invalid_fixture_maps_to_schema_mismatch(self):
        fixture = json.loads(
            (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        )
        del fixture["status"]
        self.assertEqual(self.classify_fixture(json.dumps(fixture)).reason, "schema_mismatch")

    def test_valid_fixture_with_wrong_provenance_maps_to_provenance_mismatch(self):
        payload = (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        self.assertEqual(
            self.classify_fixture(payload, expected_fixture_sha="0" * 64).reason,
            "provenance_mismatch",
        )

    def test_semantic_mismatch_precedes_simultaneous_provenance_mismatch(self):
        fixture = json.loads(
            (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        )
        fixture["display"]["summaryMs"]["p50"] = 999.0
        self.assertEqual(
            self.classify_fixture(
                json.dumps(fixture),
                expected_fixture_sha="0" * 64,
            ).reason,
            "schema_mismatch",
        )

    def test_footprint_delta_mismatch_maps_to_schema_mismatch(self):
        fixture = json.loads(
            (ROOT / "examples/native/profile/schema/passing-scroll.json").read_text()
        )
        fixture["footprint"]["deltaBytes"] += 1
        self.assertEqual(self.classify_fixture(json.dumps(fixture)).reason, "schema_mismatch")

    def test_collector_cli_returns_structured_classification(self):
        fixture = self.passing_fixture
        result = subprocess.run(
            [
                "python3", COLLECTOR_MODULE,
                "--timed-out", "0",
                "--marker-present", "1",
                "--marker-status", "passed",
                "--copy-succeeded", "1",
                "--result", ROOT / "examples/native/profile/schema/passing-scroll.json",
                "--schema", ROOT / "examples/native/profile/schema/native-profile-v1.schema.json",
                "--expected-run-id", fixture["runId"],
                "--expected-profile", "scroll",
                "--expected-git-revision", fixture["build"]["gitRevision"],
                "--expected-git-tree-state", "clean",
                "--expected-fixture-sha", fixture["fixture"]["utf8Sha256"],
                "--expected-profile-harness-version", "1",
                "--expected-ffi-abi-version", "11",
                "--expected-build-configuration", "Profile",
                "--expected-platform", "ios",
                "--marker-run-id", fixture["runId"],
                "--marker-profile", "scroll",
                "--marker-error-stage", "none",
                "--marker-path", "Documents/pine-profile-result.json",
                "--expected-marker-path", "Documents/pine-profile-result.json",
            ],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertEqual(
            json.loads(result.stdout),
            {
                "exitCode": 0,
                "processExitStatus": None,
                "reason": "success",
                "result": {
                    "diagnostic": None,
                    "jsonParsed": True,
                    "provenanceValid": True,
                    "schemaValid": True,
                },
            },
        )

    def test_runners_delegate_result_classification_to_shared_collector(self):
        for relative_path in (
            "scripts/run-android-native-profile.sh",
        ):
            source = (ROOT / relative_path).read_text(encoding="utf-8")
            self.assertNotIn("json.loads", source, relative_path)
            self.assertNotIn("validate-native-profile.py", source, relative_path)
            self.assertNotIn("--json-parsed", source, relative_path)
            self.assertIn("--result", source, relative_path)


class RunnerFixtureMatrixTests(unittest.TestCase):
    def assert_matrix_passes(self, script):
        result = subprocess.run(
            [script],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        self.assertEqual(result.returncode, 0, result.stdout)

    def test_android_runner_uses_shared_collector_matrix(self):
        self.assert_matrix_passes(ANDROID_RUNNER_MATRIX)


class StaticSourceMutationTests(unittest.TestCase):
    maxDiff = None

    def setUp(self):
        self.worktree_status = subprocess.check_output(
            ["git", "status", "--porcelain=v1", "-z"], cwd=ROOT
        )
        self.temporary_directory = tempfile.TemporaryDirectory(prefix="pine-profile-mutation-")
        self.repository = pathlib.Path(self.temporary_directory.name) / "repository"
        self.repository.mkdir()
        archive = subprocess.Popen(["git", "archive", "HEAD"], cwd=ROOT, stdout=subprocess.PIPE)
        subprocess.run(["tar", "-x", "-C", self.repository], stdin=archive.stdout, check=True)
        archive.stdout.close()
        self.assertEqual(archive.wait(), 0)

    def tearDown(self):
        temporary_root = pathlib.Path(self.temporary_directory.name)
        self.temporary_directory.cleanup()
        self.assertFalse(temporary_root.exists(), "temporary mutation repository was not removed")
        self.assertEqual(
            subprocess.check_output(["git", "status", "--porcelain=v1", "-z"], cwd=ROOT),
            self.worktree_status,
            "source mutation test changed the real worktree",
        )

    def replace_once(self, relative_path, old, new):
        path = self.repository / relative_path
        source = path.read_text(encoding="utf-8")
        self.assertEqual(source.count(old), 1, f"mutation anchor changed in {relative_path}")
        path.write_text(source.replace(old, new), encoding="utf-8")

    def run_checker(self):
        return subprocess.run(
            ["python3", SOURCE_CHECKER, "--root", self.repository, "--source-only"],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )

    def assert_rejected(self, expected_reason):
        result = self.run_checker()
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(expected_reason, result.stdout)

    def test_unmodified_archive_satisfies_source_contract(self):
        result = self.run_checker()
        self.assertEqual(result.returncode, 0, result.stdout)

    def test_ios_non_profile_draw_clock_is_rejected(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n"
            "        _ = PineNativeProfileClock.nowNanoseconds()\n"
            "#if PINE_NATIVE_PROFILE",
        )
        self.assert_rejected("iOS profile clock escaped PINE_NATIVE_PROFILE")

    def test_ios_non_profile_lookup_clock_is_rejected(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "#else\n        var errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in\n",
            "#else\n"
            "        _ = PineNativeProfileClock.nowNanoseconds()\n"
            "        var errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in\n",
        )
        self.assert_rejected("iOS profile clock escaped PINE_NATIVE_PROFILE")

    def test_ios_profile_guard_or_bypass_is_rejected(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE || DEBUG",
        )
        self.assert_rejected("iOS profile clock escaped PINE_NATIVE_PROFILE")

    def test_ios_profile_guard_elseif_or_bypass_is_rejected(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n#if false\n#elseif PINE_NATIVE_PROFILE || DEBUG",
        )
        self.assert_rejected("iOS profile clock escaped PINE_NATIVE_PROFILE")

    def test_ios_profile_guard_compound_negation_bypass_is_rejected(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n#if !(PINE_NATIVE_PROFILE && DEBUG)",
        )
        self.assert_rejected("iOS profile clock escaped PINE_NATIVE_PROFILE")

    def test_ios_profile_guard_valid_and_condition_is_accepted(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n#if defined(PINE_NATIVE_PROFILE) && DEBUG",
        )
        result = self.run_checker()
        self.assertEqual(result.returncode, 0, result.stdout)

    def test_ios_profile_guard_else_bypass_is_rejected(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n"
            "#if PINE_NATIVE_PROFILE\n"
            "#else\n"
            "private let nonProfileClock = PineNativeProfileClock.nowNanoseconds()\n"
            "#endif\n"
            "#if PINE_NATIVE_PROFILE",
        )
        self.assert_rejected("iOS profile clock escaped PINE_NATIVE_PROFILE")

    def test_ios_profile_guard_valid_elseif_and_condition_is_accepted(self):
        self.replace_once(
            "examples/native/ios/PineNativeRendererSample.swift",
            "    public override func draw(_ rect: CGRect) {\n#if PINE_NATIVE_PROFILE",
            "    public override func draw(_ rect: CGRect) {\n"
            "#if false\n#elseif defined(PINE_NATIVE_PROFILE) && DEBUG",
        )
        result = self.run_checker()
        self.assertEqual(result.returncode, 0, result.stdout)

    def test_missing_collector_in_requested_root_is_rejected(self):
        (self.repository / "scripts/native_profile_collector.py").unlink()
        self.assert_rejected("missing source contract input: scripts/native_profile_collector.py")

    def test_android_standard_probe_clock_and_recorder_read_is_rejected(self):
        self.replace_once(
            "examples/native/android/app/src/standard/java/dev/pine/sample/PineNativeProfileProbe.kt",
            "package dev.pine.sample\n",
            "package dev.pine.sample\n\n"
            "private val standardProbeLeak = run {\n"
            "    android.os.SystemClock.elapsedRealtimeNanos()\n"
            "    Class.forName(\"dev.pine.sample.PineNative\" + \"Profile\" + \"Recorder\")\n"
            "        .getDeclaredField(\"current\").get(null)\n"
            "}\n",
        )
        self.assert_rejected("Android standard probe reads clock or recorder")

    def test_ios_display_callback_encode_is_rejected(self):
        self.replace_once(
            "examples/native/ios/profile/PineNativeProfileController.swift",
            "    fileprivate func displayLinkDidFire(_ link: CADisplayLink) {\n",
            "    fileprivate func displayLinkDidFire(_ link: CADisplayLink) {\n"
            "        _ = try? JSONEncoder().encode([\"callback\"])\n",
        )
        self.assert_rejected("iOS display callback encodes JSON")

    def test_android_frame_callback_encode_is_rejected(self):
        self.replace_once(
            "examples/native/android/app/src/profile/java/dev/pine/sample/PineNativeProfileController.kt",
            "    override fun doFrame(frameTimeNanos: Long) {\n",
            "    override fun doFrame(frameTimeNanos: Long) {\n"
            "        org.json.JSONObject().put(\"callback\", frameTimeNanos).toString()\n",
        )
        self.assert_rejected("Android frame callback encodes JSON")

    def test_standard_activity_launch_cannot_start_profile(self):
        self.replace_once(
            "examples/native/android/app/src/standard/java/dev/pine/sample/PineNativeProfileLaunch.kt",
            "    fun start(activity: Activity, scrollView: PineNativeScrollView) = Unit\n",
            "    fun start(activity: Activity, scrollView: PineNativeScrollView) {\n"
            "        Class.forName(\"dev.pine.sample.PineNative\" + \"ProfileController\")\n"
            "            .constructors.first().newInstance(activity, scrollView, null)\n"
            "    }\n",
        )
        self.assert_rejected("Android standard launch starts profile")


class CrossPlatformParityTests(unittest.TestCase):
    def run_parity(self, *arguments, env=None):
        return subprocess.run(
            [PARITY_CHECKER, *arguments],
            cwd=ROOT,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )

    def _write_owned_parity_directory(self, directory, parity_io, label):
        directory.mkdir(exist_ok=True)
        for name in parity_io.GENERATED_FILES:
            if name == "parity-manifest.json":
                content = json.dumps({"generatedFiles": list(parity_io.GENERATED_FILES)})
            else:
                content = f"{label}:{name}"
            (directory / name).write_text(content, encoding="utf-8")
        return {
            path.name: path.read_bytes()
            for path in sorted(directory.iterdir())
        }

    def _assert_no_private_wrappers(self, parent):
        self.assertEqual(list(pathlib.Path(parent).glob(".*.staging-*")), [])

    def test_native_encoders_emit_equivalent_results(self):
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-") as parent:
            output = pathlib.Path(parent) / "output"
            result = self.run_parity("--output-dir", output)
            self.assertEqual(result.returncode, 0, result.stdout)
            manifest = json.loads((output / "parity-manifest.json").read_text())
            self.assertEqual(manifest["fixtures"], ["failed-layout", "passing-scroll"])
            self.assertEqual(manifest["comparison"], "all-normalized-fields-equal")
            self._assert_no_private_wrappers(parent)

    def test_existing_nonempty_output_directory_is_rejected_without_deleting_sentinel(self):
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-sentinel-") as output:
            sentinel = pathlib.Path(output) / "user-file.txt"
            sentinel.write_text("keep me", encoding="utf-8")
            result = self.run_parity("--output-dir", output)
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn("explicit output target must not exist", result.stdout)
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep me")

    def test_existing_empty_explicit_output_directory_is_rejected(self):
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-empty-") as output:
            result = self.run_parity("--output-dir", output)
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn("explicit output target must not exist", result.stdout)

    def test_dangerous_output_directories_are_rejected_before_rm(self):
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-rm-guard-") as directory:
            temporary = pathlib.Path(directory)
            fake_bin = temporary / "bin"
            fake_bin.mkdir()
            rm_log = temporary / "rm.log"
            fake_rm = fake_bin / "rm"
            fake_rm.write_text(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >>\"$PINE_TEST_RM_LOG\"\nexit 97\n",
                encoding="utf-8",
            )
            fake_rm.chmod(0o755)
            target = temporary / "target"
            target.mkdir()
            sentinel = target / "sentinel"
            sentinel.write_text("keep", encoding="utf-8")
            symlink = temporary / "output-link"
            symlink.symlink_to(target, target_is_directory=True)
            env = os.environ | {
                "PATH": f"{fake_bin}:{os.environ['PATH']}",
                "PINE_TEST_RM_LOG": str(rm_log),
            }
            parent_link = temporary / "parent-link"
            parent_link.symlink_to(target, target_is_directory=True)
            for dangerous in ("/", pathlib.Path.home(), ROOT, symlink, parent_link / "output"):
                with self.subTest(output=str(dangerous)):
                    result = self.run_parity("--output-dir", str(dangerous), env=env)
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertIn("unsafe output directory", result.stdout)
            self.assertFalse(rm_log.exists(), "parity checker invoked rm before rejecting an unsafe path")
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")
            self.assertTrue(symlink.is_symlink())

    def test_output_parent_must_be_owned_without_posix_group_or_world_write_bits(self):
        parity_io = load_module("native_profile_parity_io_parent_permissions", PARITY_IO_MODULE)
        for unsafe_mode in (0o720, 0o702):
            with self.subTest(mode=oct(unsafe_mode)), tempfile.TemporaryDirectory(
                prefix="pine-profile-parity-parent-permissions-"
            ) as directory:
                parent = pathlib.Path(directory)
                parent.chmod(unsafe_mode)
                workspace = None
                try:
                    with self.assertRaisesRegex(
                        parity_io.ParityIOError,
                        "output parent must be owned by the effective uid and have no POSIX group/world write bits",
                    ):
                        workspace = parity_io.ParityWorkspace.open(
                            parent / "output",
                            ROOT,
                            explicit=True,
                        )
                finally:
                    if workspace is not None:
                        workspace.close()
                    parent.chmod(0o700)
                self._assert_no_private_wrappers(parent)

    def test_output_parent_must_be_owned_by_effective_uid(self):
        parity_io = load_module("native_profile_parity_io_parent_owner", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-parent-owner-") as directory:
            parent = pathlib.Path(directory)
            parent_metadata = parent.stat()
            original_fstat = parity_io.os.fstat
            workspace = None

            def report_foreign_owner(file_descriptor):
                metadata = original_fstat(file_descriptor)
                if metadata.st_dev == parent_metadata.st_dev and metadata.st_ino == parent_metadata.st_ino:
                    values = list(metadata)
                    values[4] = os.geteuid() + 1
                    return os.stat_result(values)
                return metadata

            try:
                with mock.patch.object(parity_io.os, "fstat", side_effect=report_foreign_owner):
                    with self.assertRaisesRegex(
                        parity_io.ParityIOError,
                        "output parent must be owned by the effective uid and have no POSIX group/world write bits",
                    ):
                        workspace = parity_io.ParityWorkspace.open(
                            parent / "output",
                            ROOT,
                            explicit=True,
                        )
            finally:
                if workspace is not None:
                    workspace.close()
            self._assert_no_private_wrappers(parent)

    def test_cleanup_threat_model_documents_posix_and_unlinkat_limits(self):
        parity_io = load_module("native_profile_parity_io_threat_model", PARITY_IO_MODULE)
        self.assertIn(
            "owned by the effective UID and have no POSIX group/world write bits",
            parity_io.__doc__,
        )
        self.assertIn("unlinkat remains name-resolving", parity_io.__doc__)
        self.assertIn(
            "processes running under the same effective UID are outside this threat model",
            parity_io.__doc__,
        )
        self.assertIn(
            "Principals granted write access through ACLs or other mechanisms outside POSIX mode bits are outside this threat model",
            parity_io.__doc__,
        )
        self.assertIn(
            "Principals granted write access through ACLs or other mechanisms outside POSIX mode bits are outside this threat model",
            SOURCE_CHECKER.read_text(encoding="utf-8"),
        )

    @unittest.skipUnless(platform.system() == "Darwin", "Darwin ACL contract test")
    def test_cleanup_threat_model_explicitly_excludes_acl_writers(self):
        parity_io = load_module("native_profile_parity_io_acl_threat_model", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-acl-") as directory:
            parent = pathlib.Path(directory)
            parent.chmod(0o700)
            acl = subprocess.run(
                [
                    "chmod",
                    "+a",
                    "everyone allow write,add_file,delete_child",
                    str(parent),
                ],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
            )
            if acl.returncode != 0:
                self.skipTest(f"could not create a Darwin ACL: {acl.stdout.strip()}")
            try:
                listing = subprocess.run(
                    ["ls", "-lde", str(parent)],
                    check=True,
                    text=True,
                    stdout=subprocess.PIPE,
                ).stdout
                self.assertEqual(parent.stat().st_mode & 0o777, 0o700)
                self.assertIn("everyone allow", listing)
                self.assertIn(
                    "Principals granted write access through ACLs or other mechanisms outside POSIX mode bits are outside this threat model",
                    parity_io.__doc__,
                )
            finally:
                subprocess.run(["chmod", "-N", str(parent)], check=True)

    def test_default_output_must_have_no_posix_group_or_world_write_bits(self):
        parity_io = load_module("native_profile_parity_io_default_permissions", PARITY_IO_MODULE)
        for unsafe_mode in (0o720, 0o702):
            with self.subTest(mode=oct(unsafe_mode)), tempfile.TemporaryDirectory(
                prefix="pine-profile-parity-default-permissions-"
            ) as directory:
                target = pathlib.Path(directory) / "output"
                original_contents = self._write_owned_parity_directory(
                    target,
                    parity_io,
                    "original",
                )
                target.chmod(unsafe_mode)
                workspace = None
                try:
                    with self.assertRaisesRegex(
                        parity_io.ParityIOError,
                        "default output must be owned by the effective uid and have no POSIX group/world write bits",
                    ):
                        workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=False)
                    self.assertEqual(
                        {path.name: path.read_bytes() for path in sorted(target.iterdir())},
                        original_contents,
                    )
                finally:
                    if workspace is not None:
                        workspace.close()
                    if target.exists():
                        target.chmod(0o700)

    def test_default_output_must_be_owned_by_effective_uid(self):
        parity_io = load_module("native_profile_parity_io_default_owner", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-default-owner-") as directory:
            target = pathlib.Path(directory) / "output"
            original_contents = self._write_owned_parity_directory(target, parity_io, "original")
            target_metadata = target.stat()
            original_fstat = parity_io.os.fstat
            workspace = None

            def report_foreign_owner(file_descriptor):
                metadata = original_fstat(file_descriptor)
                if metadata.st_dev == target_metadata.st_dev and metadata.st_ino == target_metadata.st_ino:
                    values = list(metadata)
                    values[4] = os.geteuid() + 1
                    return os.stat_result(values)
                return metadata

            try:
                with mock.patch.object(parity_io.os, "fstat", side_effect=report_foreign_owner):
                    with self.assertRaisesRegex(
                        parity_io.ParityIOError,
                        "default output must be owned by the effective uid and have no POSIX group/world write bits",
                    ):
                        workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=False)
            finally:
                if workspace is not None:
                    workspace.close()
            self.assertEqual(
                {path.name: path.read_bytes() for path in sorted(target.iterdir())},
                original_contents,
            )

    def test_publish_rejects_symlink_race_without_touching_external_sentinel(self):
        parity_io = load_module("native_profile_parity_io", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            outside = parent / "outside"
            outside.mkdir()
            sentinel = outside / "sentinel"
            sentinel.write_text("keep", encoding="utf-8")
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=True)
            try:
                target.symlink_to(outside, target_is_directory=True)
                with self.assertRaisesRegex(parity_io.ParityIOError, "appeared before atomic publish"):
                    workspace.publish()
                self.assertTrue(target.is_symlink())
                self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")
                workspace.cleanup()
            finally:
                workspace.close()

    def test_atomic_publish_rejects_symlink_created_after_final_precheck(self):
        parity_io = load_module("native_profile_parity_io_atomic_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-atomic-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            outside = parent / "outside"
            outside.mkdir()
            sentinel = outside / "sentinel"
            sentinel.write_text("keep", encoding="utf-8")
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=True)
            original_rename = parity_io._rename_no_replace

            def create_symlink_then_rename(
                source_parent_fd,
                source,
                source_fd,
                destination_parent_fd,
                destination,
                expected_source_metadata,
            ):
                target.symlink_to(outside, target_is_directory=True)
                return original_rename(
                    source_parent_fd,
                    source,
                    source_fd,
                    destination_parent_fd,
                    destination,
                    expected_source_metadata,
                )

            try:
                with mock.patch.object(
                    parity_io,
                    "_rename_no_replace",
                    side_effect=create_symlink_then_rename,
                ), self.assertRaisesRegex(parity_io.ParityIOError, "appeared before atomic publish"):
                    workspace.publish()
                self.assertTrue(target.is_symlink())
                self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")
                workspace.cleanup()
            finally:
                workspace.close()

    def test_publish_never_exposes_payload_replaced_immediately_before_rename(self):
        parity_io = load_module("native_profile_parity_io_source_swap", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-source-swap-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=True)
            wrapper = parent / workspace.wrapper_name
            payload = wrapper / parity_io.PAYLOAD_NAME
            self.assertEqual(wrapper.stat().st_mode & 0o777, 0o700)
            original_contents = self._write_owned_parity_directory(payload, parity_io, "original")
            backup = wrapper / "original-payload"
            replacement_contents = None
            original_rename = parity_io._rename_no_replace

            def swap_payload_then_rename(
                source_parent_fd,
                source,
                source_fd,
                destination_parent_fd,
                destination,
                expected_source_metadata,
            ):
                nonlocal replacement_contents
                os.rename(
                    source,
                    backup.name,
                    src_dir_fd=source_parent_fd,
                    dst_dir_fd=source_parent_fd,
                )
                replacement_contents = self._write_owned_parity_directory(
                    payload,
                    parity_io,
                    "replacement",
                )
                return original_rename(
                    source_parent_fd,
                    source,
                    source_fd,
                    destination_parent_fd,
                    destination,
                    expected_source_metadata,
                )

            try:
                with mock.patch.object(
                    parity_io,
                    "_rename_no_replace",
                    side_effect=swap_payload_then_rename,
                ), self.assertRaisesRegex(parity_io.ParityIOError, "payload changed"):
                    workspace.publish()
                self.assertFalse(target.exists())
                self.assertEqual(
                    {path.name: path.read_bytes() for path in sorted(backup.iterdir())},
                    original_contents,
                )
                self.assertEqual(
                    {path.name: path.read_bytes() for path in sorted(payload.iterdir())},
                    replacement_contents,
                )
            finally:
                if payload.exists():
                    payload.rename(parent / "replacement-payload")
                if backup.exists():
                    backup.rename(payload)
                workspace.close()
            self.assertFalse(wrapper.exists())
            self.assertFalse(target.exists())

    def test_ancestor_symlink_race_publishes_only_in_captured_parent_directory(self):
        parity_io = load_module("native_profile_parity_io_ancestor_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-ancestor-race-") as directory:
            root = pathlib.Path(directory)
            first = root / "first"
            second = root / "second"
            first.mkdir()
            second.mkdir()
            (first / "nested").mkdir()
            (second / "nested").mkdir()
            first_sentinel = first / "sentinel"
            second_sentinel = second / "sentinel"
            first_sentinel.write_text("first", encoding="utf-8")
            second_sentinel.write_text("second", encoding="utf-8")
            ancestor = root / "ancestor"
            ancestor.symlink_to(first, target_is_directory=True)

            workspace = parity_io.ParityWorkspace.open(
                ancestor / "nested" / "output",
                ROOT,
                explicit=True,
            )
            original_rename = parity_io._rename_no_replace

            def switch_ancestor_then_rename(
                source_parent_fd,
                source,
                source_fd,
                destination_parent_fd,
                destination,
                expected_source_metadata,
            ):
                ancestor.unlink()
                ancestor.symlink_to(second, target_is_directory=True)
                return original_rename(
                    source_parent_fd,
                    source,
                    source_fd,
                    destination_parent_fd,
                    destination,
                    expected_source_metadata,
                )

            try:
                self.assertTrue((first / "nested" / workspace.wrapper_name).is_dir())
                with mock.patch.object(
                    parity_io,
                    "_rename_no_replace",
                    side_effect=switch_ancestor_then_rename,
                ):
                    workspace.publish()
                self.assertTrue((first / "nested" / "output").is_dir())
                self.assertFalse((second / "nested" / "output").exists())
                self.assertFalse((first / "nested" / workspace.wrapper_name).exists())
                self.assertEqual(first_sentinel.read_text(encoding="utf-8"), "first")
                self.assertEqual(second_sentinel.read_text(encoding="utf-8"), "second")
                workspace.cleanup()
                (first / "nested" / "output").rmdir()
            finally:
                workspace.close()

    def test_cleanup_rejects_payload_replaced_after_creation(self):
        parity_io = load_module("native_profile_parity_io_cleanup_inode_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-cleanup-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=True)
            wrapper = parent / workspace.wrapper_name
            payload = wrapper / parity_io.PAYLOAD_NAME
            original_contents = self._write_owned_parity_directory(payload, parity_io, "original")
            backup = wrapper / "original-payload"
            os.rename(
                parity_io.PAYLOAD_NAME,
                backup.name,
                src_dir_fd=workspace.wrapper_fd,
                dst_dir_fd=workspace.wrapper_fd,
            )
            replacement_contents = self._write_owned_parity_directory(
                payload,
                parity_io,
                "replacement",
            )

            try:
                with self.assertRaisesRegex(parity_io.ParityIOError, "changed before cleanup"):
                    workspace.cleanup()
                self.assertEqual(
                    {path.name: path.read_bytes() for path in sorted(backup.iterdir())},
                    original_contents,
                )
                self.assertEqual(
                    {path.name: path.read_bytes() for path in sorted(payload.iterdir())},
                    replacement_contents,
                )
            finally:
                if payload.exists():
                    payload.rename(parent / "replacement-payload")
                if backup.exists():
                    backup.rename(payload)
                workspace.close()
            self.assertFalse(wrapper.exists())

    def test_wrapper_quarantine_identity_check_rejects_replacement(self):
        parity_io = load_module("native_profile_parity_io_wrapper_rmdir_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-wrapper-rmdir-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=True)
            wrapper = parent / workspace.wrapper_name
            backup = parent / "original-wrapper"
            original_inode = wrapper.stat().st_ino
            replacement_inode = None
            replacement = None
            original_remove = parity_io._remove_quarantined_directory

            def swap_during_remove(parent_fd, quarantine_name, expected_metadata):
                nonlocal replacement, replacement_inode
                self.assertEqual(parent_fd, workspace.parent_fd)
                replacement = parent / quarantine_name
                os.rename(
                    quarantine_name,
                    backup.name,
                    src_dir_fd=parent_fd,
                    dst_dir_fd=parent_fd,
                )
                os.mkdir(quarantine_name, mode=0o700, dir_fd=parent_fd)
                replacement_inode = replacement.stat().st_ino
                return original_remove(parent_fd, quarantine_name, expected_metadata)

            try:
                with mock.patch.object(
                    parity_io,
                    "_remove_quarantined_directory",
                    side_effect=swap_during_remove,
                ), self.assertRaisesRegex(parity_io.ParityIOError, "quarantined directory changed"):
                    workspace.publish()
            finally:
                workspace.close()
            self.assertEqual(backup.stat().st_ino, original_inode)
            self.assertEqual(replacement.stat().st_ino, replacement_inode)

    def test_payload_quarantine_identity_check_rejects_replacement(self):
        parity_io = load_module("native_profile_parity_io_payload_rmdir_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-payload-rmdir-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=True)
            wrapper = parent / workspace.wrapper_name
            payload = wrapper / parity_io.PAYLOAD_NAME
            backup = wrapper / "original-payload"
            original_inode = payload.stat().st_ino
            replacement_inode = None
            replacement = None
            original_remove = parity_io._remove_quarantined_directory

            def swap_during_remove(parent_fd, quarantine_name, expected_metadata):
                nonlocal replacement, replacement_inode
                self.assertEqual(parent_fd, workspace.wrapper_fd)
                os.rename(
                    quarantine_name,
                    backup.name,
                    src_dir_fd=parent_fd,
                    dst_dir_fd=parent_fd,
                )
                os.mkdir(quarantine_name, mode=0o700, dir_fd=parent_fd)
                replacement = wrapper / quarantine_name
                replacement_inode = replacement.stat().st_ino
                return original_remove(parent_fd, quarantine_name, expected_metadata)

            try:
                with mock.patch.object(
                    parity_io,
                    "_remove_quarantined_directory",
                    side_effect=swap_during_remove,
                ), self.assertRaisesRegex(parity_io.ParityIOError, "quarantined directory changed"):
                    workspace.cleanup()
                self.assertEqual(backup.stat().st_ino, original_inode)
                self.assertEqual(replacement.stat().st_ino, replacement_inode)
            finally:
                if replacement is not None and replacement.exists():
                    replacement.rename(parent / "replacement-payload")
                if backup.exists():
                    backup.rename(payload)
                workspace.close()

    def test_default_quarantine_identity_check_rejects_replacement(self):
        parity_io = load_module("native_profile_parity_io_default_rmdir_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-default-rmdir-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            self._write_owned_parity_directory(target, parity_io, "original")
            backup = parent / "original-output"
            original_inode = target.stat().st_ino
            replacement_inode = None
            replacement = None
            original_remove = parity_io._remove_quarantined_directory
            workspace = None

            def swap_during_remove(parent_fd, quarantine_name, expected_metadata):
                nonlocal replacement, replacement_inode
                os.rename(
                    quarantine_name,
                    backup.name,
                    src_dir_fd=parent_fd,
                    dst_dir_fd=parent_fd,
                )
                os.mkdir(quarantine_name, mode=0o700, dir_fd=parent_fd)
                replacement = parent / quarantine_name
                replacement_inode = replacement.stat().st_ino
                return original_remove(parent_fd, quarantine_name, expected_metadata)

            try:
                with mock.patch.object(
                    parity_io,
                    "_remove_quarantined_directory",
                    side_effect=swap_during_remove,
                ):
                    try:
                        workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=False)
                    except parity_io.ParityIOError:
                        pass
            finally:
                if workspace is not None:
                    workspace.close()
            self.assertEqual(backup.stat().st_ino, original_inode)
            self.assertEqual(replacement.stat().st_ino, replacement_inode)

    def test_default_cleanup_rejects_concurrent_directory_replacement(self):
        parity_io = load_module("native_profile_parity_io_default_inode_race", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-default-race-") as directory:
            parent = pathlib.Path(directory)
            target = parent / "output"
            original_contents = self._write_owned_parity_directory(target, parity_io, "original")
            backup = parent / "original-output"
            replacement_contents = None
            original_open = parity_io.os.open
            swapped = False

            def swap_before_open(path, flags, *args, **kwargs):
                nonlocal replacement_contents, swapped
                if not swapped and path == target.name and kwargs.get("dir_fd") is not None:
                    swapped = True
                    parent_fd = kwargs["dir_fd"]
                    os.rename(
                        target.name,
                        backup.name,
                        src_dir_fd=parent_fd,
                        dst_dir_fd=parent_fd,
                    )
                    replacement_contents = self._write_owned_parity_directory(
                        target,
                        parity_io,
                        "replacement",
                    )
                return original_open(path, flags, *args, **kwargs)

            with mock.patch.object(parity_io.os, "open", side_effect=swap_before_open):
                with self.assertRaisesRegex(parity_io.ParityIOError, "changed before cleanup"):
                    parity_io.ParityWorkspace.open(target, ROOT, explicit=False)
            self.assertEqual(
                {path.name: path.read_bytes() for path in sorted(backup.iterdir())},
                original_contents,
            )
            self.assertEqual(
                {path.name: path.read_bytes() for path in sorted(target.iterdir())},
                replacement_contents,
            )

    def test_default_target_rejects_unlisted_file_without_deleting_it(self):
        parity_io = load_module("native_profile_parity_io_default_reject", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-default-reject-") as directory:
            target = pathlib.Path(directory) / "output"
            target.mkdir()
            sentinel = target / "sentinel"
            sentinel.write_text("keep", encoding="utf-8")
            with self.assertRaisesRegex(parity_io.ParityIOError, "only manifest-listed generated files"):
                parity_io.ParityWorkspace.open(target, ROOT, explicit=False)
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")

    def test_default_target_removes_only_owned_manifest_files(self):
        parity_io = load_module("native_profile_parity_io_default_owned", PARITY_IO_MODULE)
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-default-owned-") as directory:
            target = pathlib.Path(directory) / "output"
            target.mkdir()
            for name in parity_io.GENERATED_FILES:
                (target / name).write_text("generated", encoding="utf-8")
            (target / "parity-manifest.json").write_text(
                json.dumps({"generatedFiles": list(parity_io.GENERATED_FILES)}),
                encoding="utf-8",
            )
            workspace = parity_io.ParityWorkspace.open(target, ROOT, explicit=False)
            try:
                self.assertFalse(target.exists())
                self.assertTrue((target.parent / workspace.wrapper_name).is_dir())
                workspace.cleanup()
            finally:
                workspace.close()

    def test_parity_harnesses_construct_results_through_production_contracts(self):
        kotlin = (ROOT / "examples/native/profile/tests/kotlin/NativeProfileParityHost.kt").read_text()
        swift_path = ROOT / "examples/native/profile/tests/swift/NativeProfileParityHost.swift"
        self.assertTrue(swift_path.is_file())
        swift = swift_path.read_text()
        self.assertIn("PineNativeProfileJSON.createValidated(", kotlin)
        self.assertIn("PineNativeProfileAtomicWriter.writeAtomically(", kotlin)
        self.assertNotIn("decodeAndValidate", kotlin)
        self.assertNotIn("passing-scroll.json", kotlin)
        self.assertIn("PineNativeProfileResult()", swift)
        self.assertIn("PineNativeProfileResultWriter.write(", swift)
        self.assertNotIn("passing-scroll.json", swift)

    def test_factory_measurement_note_mutation_breaks_parity(self):
        source = ROOT / "examples/native/profile/tests/kotlin/NativeProfileParityHost.kt"
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-mutation-") as directory:
            mutated = pathlib.Path(directory) / source.name
            text = source.read_text(encoding="utf-8")
            anchor = '"probe overhead is not subtracted"'
            self.assertEqual(text.count(anchor), 1)
            mutated.write_text(text.replace(anchor, '"mutated factory note"'), encoding="utf-8")
            output = pathlib.Path(directory) / "output"
            result = self.run_parity(
                "--output-dir", str(output),
                "--kotlin-host", str(mutated),
            )
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn("normalized native encoder output differs", result.stdout)
            self._assert_no_private_wrappers(directory)

    def test_optimized_python_keeps_parity_and_mutation_checks_active(self):
        with tempfile.TemporaryDirectory(prefix="pine-profile-parity-optimize-") as directory:
            parent = pathlib.Path(directory)
            env = os.environ | {"PYTHONOPTIMIZE": "1"}
            passing = self.run_parity("--output-dir", parent / "passing", env=env)
            self.assertEqual(passing.returncode, 0, passing.stdout)

            source = ROOT / "examples/native/profile/tests/kotlin/NativeProfileParityHost.kt"
            mutated = parent / source.name
            text = source.read_text(encoding="utf-8")
            anchor = '"probe overhead is not subtracted"'
            mutated.write_text(text.replace(anchor, '"optimized mutation"'), encoding="utf-8")
            failing = self.run_parity(
                "--output-dir", parent / "failing",
                "--kotlin-host", mutated,
                env=env,
            )
            self.assertNotEqual(failing.returncode, 0, failing.stdout)
            self.assertIn("normalized native encoder output differs", failing.stdout)
            self._assert_no_private_wrappers(parent)


class ParityPlatformDispatchTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.platform = load_module("native_profile_parity_platform", PARITY_PLATFORM_MODULE)

    def test_darwin_uses_xcrun_and_explicit_macos_target(self):
        command = self.platform.swift_compile_command(
            "Darwin", "arm64", pathlib.Path("out"), [pathlib.Path("source.swift")]
        )
        self.assertEqual(command[:4], ["xcrun", "--sdk", "macosx", "swiftc"])
        self.assertIn("arm64-apple-macos14.0", command)

    def test_linux_uses_direct_swiftc_and_foundation_sources(self):
        command = self.platform.swift_compile_command(
            "Linux", "x86_64", pathlib.Path("out"), [pathlib.Path("Contract.swift"), pathlib.Path("Environment.swift")]
        )
        self.assertEqual(command[0], "swiftc")
        self.assertNotIn("xcrun", command)
        self.assertIn("Environment.swift", command)

    def test_unsupported_operating_system_fails_clearly(self):
        with self.assertRaisesRegex(self.platform.UnsupportedHostError, "unsupported host operating system: Plan9"):
            self.platform.swift_compile_command(
                "Plan9", "x86_64", pathlib.Path("out"), [pathlib.Path("source.swift")]
            )

    def test_unsupported_operating_system_cli_is_nonzero(self):
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr), self.assertRaises(SystemExit) as raised:
            self.platform.main(
                ["--output", "out", "source.swift"],
                host_system="Plan9",
                host_machine="x86_64",
            )
        self.assertNotEqual(raised.exception.code, 0)
        self.assertIn("unsupported host operating system: Plan9", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
