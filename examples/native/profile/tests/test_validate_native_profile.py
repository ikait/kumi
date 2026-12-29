import copy
import importlib.util
import hashlib
import json
import pathlib
import re
import subprocess
import tempfile
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[4]
VALIDATOR_PATH = ROOT / "scripts" / "validate-native-profile.py"
SCHEMA_DIR = ROOT / "examples" / "native" / "profile" / "schema"


def load_validator():
    spec = importlib.util.spec_from_file_location("validate_native_profile", VALIDATOR_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class NativeProfileValidatorTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.validator = load_validator()
        cls.schema = cls.validator.load_json(SCHEMA_DIR / "native-profile-v1.schema.json")
        cls.passing = cls.validator.load_json(SCHEMA_DIR / "passing-scroll.json")
        cls.failed_layout = cls.validator.load_json(SCHEMA_DIR / "failed-layout.json")
        cls.fixture_sha = (SCHEMA_DIR / "fixture.sha256").read_text(encoding="ascii").strip()

    def assert_schema_rejects(self, instance, schema=None):
        with self.assertRaises(self.validator.ValidationError):
            self.validator.validate_schema(instance, schema or self.schema)

    def assert_semantics_rejects(self, result, profile="scroll", abi=11):
        with self.assertRaises(self.validator.ValidationError):
            self.validator.validate_semantics(result, profile, self.fixture_sha, abi)

    def valid_accessibility_result(self):
        result = copy.deepcopy(self.passing)
        result["profile"] = "accessibility"
        result["accessibility"].update(
            {
                "queryPairCount": 4,
                "queryPairStartOffsetNs": [1000000, 2500000000, 5000000000, 7500000000],
                "firstQueryDurationNs": [100000, 100000, 100000, 100000],
                "cachedQueryDurationNs": [10000, 10000, 10000, 10000],
                "itemCount": [8, 8, 8, 8],
                "firstQueryExtractionDelta": [1, 1, 1, 1],
                "cachedQueryExtractionDelta": [0, 0, 0, 0],
                "firstQuerySummaryMs": {"p50": 0.1, "p95": 0.1, "p99": 0.1, "max": 0.1},
                "cachedQuerySummaryMs": {"p50": 0.01, "p95": 0.01, "p99": 0.01, "max": 0.01},
                "extractionAttemptDelta": 4,
            }
        )
        result["invariants"].update(
            {
                "noAccessibilityExtractionInScrollProfile": None,
                "accessibilityPairsPresentInEveryQuarter": True,
                "firstQueriesExtractOneNonEmptyTree": True,
                "cachedQueriesReuseExtraction": True,
            }
        )
        return result

    def complete_failed_result(self, stage):
        result = copy.deepcopy(self.passing)
        result["status"] = "failed"
        result["error"] = {"stage": stage, "message": f"{stage} failed"}
        return result

    def valid_android_result(self):
        result = copy.deepcopy(self.passing)
        result["platform"]["name"] = "android"
        result["footprint"]["metric"] = "pss"
        callback_count = len(result["display"]["callbackStartOffsetNs"])
        result["display"].update(
            {
                "activeDisplayModeRefreshRateHz": 120.0,
                "cadenceSource": "display_mode",
                "scheduledPeriodNs": [],
                "displayModeId": [1] * callback_count,
                "displayModeRefreshRateHz": [120.0] * callback_count,
            }
        )
        return result

    def integral_float_arithmetic_result(self, result=None):
        result = copy.deepcopy(self.passing if result is None else result)
        for key in (
            "warmupDurationNs",
            "measureDurationNs",
            "accessibilityCadenceNs",
            "sampleCapacity",
        ):
            result["configuration"][key] = float(result["configuration"][key])
        result["scroll"]["drawStartOffsetNs"] = [
            float(value) for value in result["scroll"]["drawStartOffsetNs"]
        ]
        result["scroll"]["drawCountByQuarter"] = [
            float(value) for value in result["scroll"]["drawCountByQuarter"]
        ]
        result["display"]["scheduledPeriodNs"] = [
            float(value) for value in result["display"]["scheduledPeriodNs"]
        ]
        return result

    def run_cli(self, result):
        with tempfile.NamedTemporaryFile("w", suffix=".json") as stream:
            json.dump(result, stream)
            stream.flush()
            return subprocess.run(
                [
                    "python3",
                    str(VALIDATOR_PATH),
                    stream.name,
                    "--profile",
                    result["profile"],
                    "--fixture-sha-file",
                    str(SCHEMA_DIR / "fixture.sha256"),
                    "--abi",
                    "11",
                ],
                capture_output=True,
                text=True,
                check=False,
            )

    def test_checked_in_fixtures_match_schema(self):
        self.validator.validate_schema(self.passing, self.schema)
        self.validator.validate_schema(self.failed_layout, self.schema)

    def test_load_json_rejects_duplicate_keys_at_every_depth(self):
        payloads = (
            '{"status":"failed","status":"passed"}',
            '{"fixture":{"utf8Sha256":"first","utf8Sha256":"second"}}',
            '{"build":{"buildConfiguration":"Debug","buildConfiguration":"Profile"}}',
        )
        for payload in payloads:
            with self.subTest(payload=payload), tempfile.NamedTemporaryFile("w", suffix=".json") as stream:
                stream.write(payload)
                stream.flush()
                with self.assertRaisesRegex(ValueError, "duplicate JSON object key"):
                    self.validator.load_json(pathlib.Path(stream.name))

    def test_native_fixture_helpers_have_the_checked_in_digest(self):
        swift_source = (ROOT / "examples/native/ios/PineNativeRendererSample.swift").read_text()
        for flavor in ("standard", "profile"):
            kotlin_source = (
                ROOT
                / f"examples/native/android/app/src/{flavor}/java/dev/pine/sample/PineNativeRendererSample.kt"
            ).read_text()
            with self.subTest(flavor=flavor):
                ios_bytes, android_bytes = self.validator.native_fixture_bytes_from_sources(
                    swift_source, kotlin_source
                )
                self.assertEqual(ios_bytes, android_bytes)
                self.assertEqual(hashlib.sha256(ios_bytes).hexdigest(), self.fixture_sha)

    def test_native_fixture_helper_source_mutations_are_rejected(self):
        swift_source = (ROOT / "examples/native/ios/PineNativeRendererSample.swift").read_text()
        for flavor in ("standard", "profile"):
            kotlin_source = (
                ROOT
                / f"examples/native/android/app/src/{flavor}/java/dev/pine/sample/PineNativeRendererSample.kt"
            ).read_text()
            mutations = (
                (
                    swift_source.replace(
                        'return "<html><body>\\(body)</body></html>"',
                        'return "<html><main>\\(body)</main></html>"',
                    ),
                    kotlin_source,
                ),
                (
                    swift_source,
                    kotlin_source.replace(
                        "repeat(repetitions.coerceAtLeast(1))",
                        "repeat(63)",
                    ),
                ),
                (
                    swift_source,
                    kotlin_source.replace(
                        'return "<html><body>$body</body></html>"',
                        'return "<html><main>$body</main></html>"',
                    ),
                ),
            )

            for mutation_index, (ios_source, android_source) in enumerate(mutations):
                with self.subTest(flavor=flavor, mutation=mutation_index):
                    with self.assertRaises(self.validator.ValidationError):
                        self.validator.native_fixture_bytes_from_sources(ios_source, android_source)

    def test_schema_evaluator_supports_nullable_type_unions(self):
        schema = {"type": ["integer", "null"]}
        self.validator.validate_schema(None, schema)
        self.validator.validate_schema(1, schema)
        self.assert_schema_rejects("1", schema)

    def test_json_schema_numeric_equality_and_integral_float_integer(self):
        self.validator.validate_schema(1.0, {"type": "integer"})
        self.validator.validate_schema(1.0, {"const": 1})
        self.validator.validate_schema(1, {"enum": [1.0]})
        self.assert_schema_rejects(True, {"const": 1})
        self.assert_schema_rejects(True, {"enum": [1]})
        self.assert_schema_rejects(1.5, {"type": "integer"})

    def test_json_schema_handles_arbitrarily_large_integers(self):
        huge = 10**1000
        self.validator.validate_schema(huge, {"type": "integer", "minimum": 0})
        self.validator.validate_schema(huge, {"type": "number", "minimum": 0})

    def test_semantics_accept_integral_float_integer_arithmetic(self):
        scroll = self.integral_float_arithmetic_result()
        self.validator.validate_schema(scroll, self.schema)
        self.validator.validate_semantics(scroll, "scroll", self.fixture_sha, 11)

        accessibility = self.integral_float_arithmetic_result(self.valid_accessibility_result())
        accessibility["accessibility"]["queryPairStartOffsetNs"] = [
            float(value) for value in accessibility["accessibility"]["queryPairStartOffsetNs"]
        ]
        self.validator.validate_schema(accessibility, self.schema)
        self.validator.validate_semantics(accessibility, "accessibility", self.fixture_sha, 11)

    def test_cli_handles_integral_and_invalid_float_integers_cleanly(self):
        valid = self.run_cli(self.integral_float_arithmetic_result())
        self.assertEqual(valid.returncode, 0)
        self.assertNotIn("Traceback", valid.stderr)

        measure_duration = self.passing["configuration"]["measureDurationNs"]
        for invalid_value in (1000.5, True, float(measure_duration)):
            invalid = self.integral_float_arithmetic_result()
            invalid["scroll"]["drawStartOffsetNs"][0] = invalid_value
            completed = self.run_cli(invalid)
            with self.subTest(invalid_value=invalid_value):
                self.assertEqual(completed.returncode, 1)
                self.assertIn("native profile validation failed", completed.stderr)
                self.assertNotIn("Traceback", completed.stderr)

    def test_cli_rejects_nonconforming_huge_integer_without_traceback(self):
        result = copy.deepcopy(self.passing)
        result["fixture"]["repetitions"] = 10**1000
        with tempfile.NamedTemporaryFile("w", suffix=".json") as stream:
            json.dump(result, stream)
            stream.flush()
            completed = subprocess.run(
                [
                    "python3",
                    str(VALIDATOR_PATH),
                    stream.name,
                    "--profile",
                    "scroll",
                    "--fixture-sha-file",
                    str(SCHEMA_DIR / "fixture.sha256"),
                    "--abi",
                    "11",
                ],
                capture_output=True,
                text=True,
                check=False,
            )

        self.assertEqual(completed.returncode, 1)
        self.assertIn("native profile validation failed", completed.stderr)
        self.assertNotIn("Traceback", completed.stderr)

    def test_schema_evaluator_supports_required(self):
        schema = {"type": "object", "required": ["value"], "additionalProperties": True}
        self.assert_schema_rejects({}, schema)

    def test_schema_evaluator_supports_enum_and_const(self):
        self.validator.validate_schema("ios", {"enum": ["ios", "android"]})
        self.validator.validate_schema(1, {"const": 1})
        self.assert_schema_rejects("web", {"enum": ["ios", "android"]})
        self.assert_schema_rejects(2, {"const": 1})

    def test_schema_evaluator_supports_items_and_max_items(self):
        schema = {"type": "array", "items": {"type": "integer"}, "maxItems": 2}
        self.validator.validate_schema([1, 2], schema)
        self.assert_schema_rejects([1, "2"], schema)
        self.assert_schema_rejects([1, 2, 3], schema)

    def test_schema_evaluator_supports_additional_properties(self):
        schema = {
            "type": "object",
            "properties": {"value": {"type": "integer"}},
            "additionalProperties": False,
        }
        self.assert_schema_rejects({"value": 1, "extra": 2}, schema)

    def test_schema_evaluator_supports_pattern_and_minimum(self):
        self.validator.validate_schema("abcd", {"type": "string", "pattern": "^[a-f]+$"})
        self.validator.validate_schema(0, {"type": "integer", "minimum": 0})
        self.assert_schema_rejects("xyz", {"type": "string", "pattern": "^[a-f]+$"})
        self.assert_schema_rejects(-1, {"type": "integer", "minimum": 0})

    def test_bool_is_not_an_integer_or_number(self):
        self.assert_schema_rejects(True, {"type": "integer"})
        self.assert_schema_rejects(False, {"type": "number"})

    def test_load_json_rejects_non_finite_constants(self):
        for constant in ("NaN", "Infinity", "-Infinity"):
            with self.subTest(constant=constant), tempfile.NamedTemporaryFile("w", suffix=".json") as stream:
                stream.write('{"value": ' + constant + "}")
                stream.flush()
                with self.assertRaises(ValueError):
                    self.validator.load_json(stream.name)

    def test_structural_mutations_are_rejected(self):
        mutations = []
        missing_required = copy.deepcopy(self.passing)
        del missing_required["runId"]
        mutations.append(missing_required)
        wrong_unit_shape = copy.deepcopy(self.passing)
        wrong_unit_shape["configuration"]["measureDurationNs"] = "10s"
        mutations.append(wrong_unit_shape)
        extra_property = copy.deepcopy(self.passing)
        extra_property["display"]["frames"] = 2
        mutations.append(extra_property)
        overlong_array = copy.deepcopy(self.passing)
        overlong_array["display"]["callbackStartOffsetNs"] = [0] * 8193
        mutations.append(overlong_array)
        bad_sha = copy.deepcopy(self.passing)
        bad_sha["fixture"]["utf8Sha256"] = "not-a-sha"
        mutations.append(bad_sha)
        negative_count = copy.deepcopy(self.passing)
        negative_count["scroll"]["drawSampleOverflowCount"] = -1
        mutations.append(negative_count)
        null_footprint_metric = copy.deepcopy(self.failed_layout)
        null_footprint_metric["footprint"]["metric"] = None
        mutations.append(null_footprint_metric)

        for instance in mutations:
            with self.subTest(instance=instance):
                self.assert_schema_rejects(instance)

    def test_checked_in_fixtures_match_semantics(self):
        self.validator.validate_semantics(self.passing, "scroll", self.fixture_sha, 11)
        self.validator.validate_semantics(self.failed_layout, "scroll", self.fixture_sha, 11)

    def test_ios_display_cardinality(self):
        for key, value in (
            ("scheduledPeriodNs", [8333333]),
            ("callbackIntervalNs", []),
            ("displayModeId", [1]),
            ("displayModeRefreshRateHz", [120.0]),
        ):
            result = copy.deepcopy(self.passing)
            result["display"][key] = value
            with self.subTest(key=key):
                self.assert_semantics_rejects(result)

    def test_android_display_cardinality(self):
        result = copy.deepcopy(self.passing)
        result["platform"]["name"] = "android"
        result["footprint"]["metric"] = "pss"
        result["display"].update(
            {
                "activeDisplayModeRefreshRateHz": 120.0,
                "cadenceSource": "display_mode",
                "scheduledPeriodNs": [],
                "displayModeId": [1, 1],
                "displayModeRefreshRateHz": [120.0, 120.0],
            }
        )
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

        for key, value in (
            ("scheduledPeriodNs", [8333333]),
            ("callbackIntervalNs", []),
            ("displayModeId", [1]),
            ("displayModeRefreshRateHz", [120.0]),
        ):
            mutated = copy.deepcopy(result)
            mutated["display"][key] = value
            with self.subTest(key=key):
                self.assert_semantics_rejects(mutated)

    def test_draw_and_lookup_start_duration_cardinality(self):
        for key in ("drawDurationNs", "visibleLookupStartOffsetNs"):
            result = copy.deepcopy(self.passing)
            result["scroll"][key] = []
            with self.subTest(key=key):
                self.assert_semantics_rejects(result)

    def test_passing_fixture_draw_samples_match_raw_quarters(self):
        scroll = self.passing["scroll"]
        measure_duration_ns = self.passing["configuration"]["measureDurationNs"]
        self.assertEqual(len(scroll["drawStartOffsetNs"]), len(scroll["drawDurationNs"]))

        derived_counts = [0, 0, 0, 0]
        for start in scroll["drawStartOffsetNs"]:
            self.assertGreaterEqual(start, 0)
            self.assertLess(start, measure_duration_ns)
            derived_counts[start * 4 // measure_duration_ns] += 1

        self.assertEqual(derived_counts, scroll["drawCountByQuarter"])
        self.assertEqual(
            all(count > 0 for count in derived_counts),
            self.passing["invariants"]["drawPresentInEveryQuarter"],
        )

    def test_draw_quarter_counts_are_derived_from_raw_starts(self):
        result = copy.deepcopy(self.passing)
        result["scroll"].update(
            {
                "drawStartOffsetNs": [1000, 2000, 3000, 4000],
                "drawDurationNs": [2000000, 2000000, 2000000, 2000000],
                "drawCountByQuarter": [1, 1, 1, 1],
            }
        )
        self.assert_semantics_rejects(result)

    def test_draw_start_offsets_must_be_inside_measurement(self):
        measure_duration_ns = self.passing["configuration"]["measureDurationNs"]
        for invalid_start in (-1, measure_duration_ns):
            result = copy.deepcopy(self.passing)
            result["scroll"]["drawStartOffsetNs"][0] = invalid_start
            with self.subTest(invalid_start=invalid_start):
                self.assert_semantics_rejects(result)

    def test_accessibility_pair_arrays_are_atomic_and_match_count(self):
        result = self.valid_accessibility_result()
        self.validator.validate_semantics(result, "accessibility", self.fixture_sha, 11)

        for key in (
            "queryPairStartOffsetNs",
            "firstQueryDurationNs",
            "cachedQueryDurationNs",
            "itemCount",
            "firstQueryExtractionDelta",
            "cachedQueryExtractionDelta",
        ):
            mutated = copy.deepcopy(result)
            mutated["accessibility"][key] = []
            with self.subTest(key=key):
                self.assert_semantics_rejects(mutated, profile="accessibility")

    def test_summaries_require_nonempty_untruncated_samples(self):
        mutations = []
        empty_display = copy.deepcopy(self.passing)
        empty_display["display"].update(
            {"callbackStartOffsetNs": [], "callbackIntervalNs": [], "scheduledPeriodNs": [], "summaryMs": {"p50": 0, "p95": 0, "p99": 0, "max": 0}}
        )
        mutations.append(empty_display)
        overflowed_draw = copy.deepcopy(self.passing)
        overflowed_draw["scroll"]["drawSampleOverflowCount"] = 1
        mutations.append(overflowed_draw)
        empty_queries = copy.deepcopy(self.passing)
        empty_queries["accessibility"]["firstQuerySummaryMs"] = {"p50": 0, "p95": 0, "p99": 0, "max": 0}
        mutations.append(empty_queries)

        for result in mutations:
            with self.subTest(result=result):
                self.assert_semantics_rejects(result)

    def test_nonempty_untruncated_samples_require_summaries(self):
        for owner, key in (
            ("display", "summaryMs"),
            ("scroll", "drawSummaryMs"),
            ("scroll", "visibleLookupSummaryMs"),
        ):
            result = copy.deepcopy(self.passing)
            result[owner][key] = None
            with self.subTest(owner=owner, key=key):
                self.assert_semantics_rejects(result)

    def test_reported_summaries_match_nearest_rank_raw_samples(self):
        mutations = []
        for owner, summary_key, metric in (
            ("display", "summaryMs", "p50"),
            ("scroll", "drawSummaryMs", "p95"),
            ("scroll", "visibleLookupSummaryMs", "max"),
        ):
            result = copy.deepcopy(self.passing)
            result[owner][summary_key][metric] += 0.001
            mutations.append((result, "scroll"))

        for summary_key in ("firstQuerySummaryMs", "cachedQuerySummaryMs"):
            result = self.valid_accessibility_result()
            result["accessibility"][summary_key]["p99"] += 0.001
            mutations.append((result, "accessibility"))

        for result, profile in mutations:
            with self.subTest(profile=profile, result=result):
                self.assert_semantics_rejects(result, profile=profile)

    def test_reported_ios_and_android_cadence_metrics_match_raw_samples(self):
        ios_nominal = copy.deepcopy(self.passing)
        ios_nominal["display"]["nominalPeriodNs"] += 1
        self.assert_semantics_rejects(ios_nominal)

        ios_missed = copy.deepcopy(self.passing)
        ios_missed["display"]["estimatedMissedPeriods"] += 1
        self.assert_semantics_rejects(ios_missed)

        android_nominal = self.valid_android_result()
        android_nominal["display"]["nominalPeriodNs"] += 1
        self.assert_semantics_rejects(android_nominal)

        android_missed = self.valid_android_result()
        android_missed["display"]["estimatedMissedPeriods"] += 1
        self.assert_semantics_rejects(android_missed)

        unavailable = self.valid_android_result()
        unavailable["display"]["observedEffectiveRefreshRateHz"] = 60.0
        unavailable["display"]["estimatedMissedPeriods"] = None
        unavailable["display"]["missedEstimateUnavailableReason"] = "cadence_mismatch"
        self.validator.validate_semantics(unavailable, "scroll", self.fixture_sha, 11)

        false_unavailable = self.valid_android_result()
        false_unavailable["display"]["estimatedMissedPeriods"] = None
        false_unavailable["display"]["missedEstimateUnavailableReason"] = "cadence_mismatch"
        self.assert_semantics_rejects(false_unavailable)

    def test_profile_specific_invariant_nullability(self):
        scroll = copy.deepcopy(self.passing)
        scroll["invariants"]["accessibilityPairsPresentInEveryQuarter"] = True
        self.assert_semantics_rejects(scroll)

        accessibility = self.valid_accessibility_result()
        accessibility["invariants"]["noAccessibilityExtractionInScrollProfile"] = True
        self.assert_semantics_rejects(accessibility, profile="accessibility")

    def test_reported_common_and_scroll_invariants_match_raw_measurements(self):
        mutations = []
        relayout = copy.deepcopy(self.passing)
        relayout["counters"]["coreRelayoutAttemptDelta"] = 3
        mutations.append(relayout)
        host_shaping = copy.deepcopy(self.passing)
        host_shaping["counters"]["hostShaperInvocationDelta"] = 3
        mutations.append(host_shaping)
        extraction = copy.deepcopy(self.passing)
        extraction["accessibility"]["extractionAttemptDelta"] = 1
        mutations.append(extraction)
        buffer_growth = copy.deepcopy(self.passing)
        buffer_growth["counters"]["visibleBufferResizeDelta"] = 1
        mutations.append(buffer_growth)
        missing_display = copy.deepcopy(self.passing)
        missing_display["display"].update(
            {"callbackStartOffsetNs": [], "callbackIntervalNs": [], "scheduledPeriodNs": [], "summaryMs": None}
        )
        mutations.append(missing_display)
        zero_quarter = copy.deepcopy(self.passing)
        zero_quarter["scroll"]["drawCountByQuarter"] = [1, 0, 1, 1]
        mutations.append(zero_quarter)
        low_draw_ratio = copy.deepcopy(self.passing)
        callback_starts = [index * 8333000 for index in range(9)]
        low_draw_ratio["display"].update(
            {
                "callbackStartOffsetNs": callback_starts,
                "callbackIntervalNs": [8333000] * 8,
                "scheduledPeriodNs": [8333333] * 9,
            }
        )
        mutations.append(low_draw_ratio)
        zero_distance = copy.deepcopy(self.passing)
        zero_distance["scroll"]["absoluteDistanceLogicalPx"] = 0.0
        mutations.append(zero_distance)

        for mutation in mutations:
            with self.subTest(mutation=mutation):
                self.assert_semantics_rejects(mutation)

    def test_reported_accessibility_invariants_match_query_samples(self):
        result = self.valid_accessibility_result()
        mutations = []
        missing_quarters = copy.deepcopy(result)
        missing_quarters["accessibility"]["queryPairStartOffsetNs"] = [1000000, 2000000, 3000000, 4000000]
        mutations.append(missing_quarters)
        empty_tree = copy.deepcopy(result)
        empty_tree["accessibility"]["itemCount"][2] = 0
        mutations.append(empty_tree)
        wrong_first_delta = copy.deepcopy(result)
        wrong_first_delta["accessibility"]["firstQueryExtractionDelta"][1] = 0
        mutations.append(wrong_first_delta)
        wrong_cached_delta = copy.deepcopy(result)
        wrong_cached_delta["accessibility"]["cachedQueryExtractionDelta"][3] = 1
        mutations.append(wrong_cached_delta)

        for mutation in mutations:
            with self.subTest(mutation=mutation):
                self.assert_semantics_rejects(mutation, profile="accessibility")

    def test_reported_eligibility_matches_raw_display_data(self):
        mutations = []
        slow_ios_cadence = copy.deepcopy(self.passing)
        slow_ios_cadence["display"]["scheduledPeriodNs"] = [10000000, 10000000]
        mutations.append(slow_ios_cadence)
        unstable_ios = copy.deepcopy(self.passing)
        unstable_ios["display"]["displayModeChangeCount"] = 1
        mutations.append(unstable_ios)

        android_mode_change = copy.deepcopy(self.passing)
        android_mode_change["platform"]["name"] = "android"
        android_mode_change["footprint"]["metric"] = "pss"
        android_mode_change["display"].update(
            {
                "activeDisplayModeRefreshRateHz": 60.0,
                "cadenceSource": "display_mode",
                "nominalPeriodNs": None,
                "scheduledPeriodNs": [],
                "displayModeId": [1, 2],
                "displayModeRefreshRateHz": [120.0, 60.0],
                "displayModeChangeCount": 1,
                "estimatedMissedPeriods": None,
                "missedEstimateUnavailableReason": "mode_changed",
            }
        )
        mutations.append(android_mode_change)

        slow_android_request = copy.deepcopy(self.passing)
        slow_android_request["platform"]["name"] = "android"
        slow_android_request["footprint"]["metric"] = "pss"
        slow_android_request["display"].update(
            {
                "activeDisplayModeRefreshRateHz": 120.0,
                "cadenceSource": "display_mode",
                "scheduledPeriodNs": [],
                "displayModeId": [1, 1],
                "displayModeRefreshRateHz": [120.0, 120.0],
            }
        )
        slow_android_request["display"]["requestedFrameRateRangeHz"]["preferred"] = 60.0
        mutations.append(slow_android_request)

        for mutation in mutations:
            with self.subTest(mutation=mutation):
                self.assert_semantics_rejects(mutation)

    def test_passed_requires_no_error_true_invariants_and_zero_overflow(self):
        error_result = copy.deepcopy(self.passing)
        error_result["error"] = {"stage": "draw", "message": "draw failed"}
        false_invariant = copy.deepcopy(self.passing)
        false_invariant["invariants"]["scrollDistancePositive"] = False
        overflow = copy.deepcopy(self.passing)
        overflow["display"]["sampleOverflowCount"] = 1
        overflow["display"]["summaryMs"] = None

        for result in (error_result, false_invariant, overflow):
            with self.subTest(result=result):
                self.assert_semantics_rejects(result)

    def test_passed_requires_complete_metadata_and_eligibility(self):
        mutations = []
        null_eligibility = copy.deepcopy(self.passing)
        null_eligibility["baselineEligibility"]["displayModeStable"] = None
        null_eligibility["baselineEligibility"]["eligibleFor120HzBaseline"] = None
        mutations.append(null_eligibility)
        null_display_metadata = copy.deepcopy(self.passing)
        null_display_metadata["display"]["maximumRefreshRateHz"] = None
        mutations.append(null_display_metadata)
        unavailable_ios_estimate = copy.deepcopy(self.passing)
        unavailable_ios_estimate["display"]["estimatedMissedPeriods"] = None
        unavailable_ios_estimate["display"]["missedEstimateUnavailableReason"] = "cadence_mismatch"
        mutations.append(unavailable_ios_estimate)

        for mutation in mutations:
            with self.subTest(mutation=mutation):
                self.assert_semantics_rejects(mutation)

    def test_passed_enforces_platform_cadence_source(self):
        ios = copy.deepcopy(self.passing)
        ios["display"]["cadenceSource"] = "display_mode"
        self.assert_semantics_rejects(ios)

        android = self.valid_android_result()
        android["display"]["cadenceSource"] = "target_timestamp"
        self.assert_semantics_rejects(android)

    def test_passed_allows_android_unsupported_request_and_cadence_mismatch(self):
        result = self.valid_android_result()
        result["display"]["requestedFrameRateRangeHz"] = {
            "min": None,
            "max": None,
            "preferred": None,
        }
        result["display"]["observedEffectiveRefreshRateHz"] = 60.0
        result["display"]["estimatedMissedPeriods"] = None
        result["display"]["missedEstimateUnavailableReason"] = "cadence_mismatch"
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

    def test_failed_requires_error(self):
        result = copy.deepcopy(self.failed_layout)
        result["error"] = None
        self.assert_semantics_rejects(result)

    def test_sample_overflow_requires_positive_owning_overflow_count(self):
        result = copy.deepcopy(self.failed_layout)
        result["error"] = {"stage": "sample_overflow", "message": "sample capacity exhausted"}
        result["scroll"].update(
            {
                "viewportWidthLogicalPx": 390.0,
                "viewportHeightLogicalPx": 844.0,
                "contentHeightLogicalPx": 5000.0,
                "startOffsetLogicalPx": 0.0,
                "endOffsetLogicalPx": 0.0,
                "absoluteDistanceLogicalPx": 0.0,
            }
        )
        self.assert_semantics_rejects(result)

        result["scroll"]["drawSampleOverflowCount"] = 1
        result["display"]["callbackStartOffsetNs"] = [0]
        result["display"]["scheduledPeriodNs"] = [8333333]
        result["display"]["nominalPeriodNs"] = 8333333
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

    def test_warmup_display_overflow_is_valid_without_measurement_samples(self):
        result = copy.deepcopy(self.failed_layout)
        result["error"] = {"stage": "sample_overflow", "message": "warm-up callback buffer overflowed"}
        result["scroll"].update(
            {
                "viewportWidthLogicalPx": 390.0,
                "viewportHeightLogicalPx": 844.0,
                "contentHeightLogicalPx": 5000.0,
                "startOffsetLogicalPx": 0.0,
                "endOffsetLogicalPx": 0.0,
                "absoluteDistanceLogicalPx": 0.0,
            }
        )
        result["display"]["sampleOverflowCount"] = 1
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

    def test_positive_overflow_requires_sample_overflow_stage(self):
        for stage in ("draw", "lifecycle_interrupted"):
            result = self.complete_failed_result(stage)
            result["scroll"]["drawSampleOverflowCount"] = 1
            result["scroll"]["drawSummaryMs"] = None
            with self.subTest(stage=stage):
                self.assert_semantics_rejects(result)

    def test_workload_integrity_requires_complete_data_and_exact_false_names(self):
        result = copy.deepcopy(self.passing)
        result["status"] = "failed"
        result["scroll"]["absoluteDistanceLogicalPx"] = 0.0
        result["invariants"]["scrollDistancePositive"] = False
        result["error"] = {"stage": "workload_integrity", "message": "scrollDistancePositive"}
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

        missing_name = copy.deepcopy(result)
        missing_name["error"]["message"] = "scroll distance was not positive"
        self.assert_semantics_rejects(missing_name)

        extra_name = copy.deepcopy(result)
        extra_name["error"]["message"] = "scrollDistancePositive noCoreRelayoutDuringMeasurement"
        self.assert_semantics_rejects(extra_name)

        incomplete = copy.deepcopy(result)
        incomplete["counters"]["coreRelayoutAttemptDelta"] = None
        self.assert_semantics_rejects(incomplete)

        truncated = copy.deepcopy(result)
        truncated["scroll"]["drawSampleOverflowCount"] = 1
        truncated["scroll"]["drawSummaryMs"] = None
        self.assert_semantics_rejects(truncated)

    def test_workload_integrity_can_report_complete_empty_sample_sets(self):
        result = copy.deepcopy(self.passing)
        result["status"] = "failed"
        result["error"] = {
            "stage": "workload_integrity",
            "message": "displayAndDrawSamplesPresent drawPresentInEveryQuarter drawToCallbackRatioAtLeastHalf",
        }
        result["scroll"].update(
            {
                "drawStartOffsetNs": [],
                "drawDurationNs": [],
                "drawSummaryMs": None,
                "visibleLookupStartOffsetNs": [],
                "visibleLookupDurationNs": [],
                "visibleLookupSummaryMs": None,
                "drawCountByQuarter": [0, 0, 0, 0],
            }
        )
        result["invariants"].update(
            {
                "displayAndDrawSamplesPresent": False,
                "drawPresentInEveryQuarter": False,
                "drawToCallbackRatioAtLeastHalf": False,
            }
        )
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

    def test_workload_integrity_requires_completed_result_metadata(self):
        result = self.complete_failed_result("workload_integrity")
        result["scroll"]["absoluteDistanceLogicalPx"] = 0.0
        result["invariants"]["scrollDistancePositive"] = False
        result["error"]["message"] = "scrollDistancePositive"

        mutations = []
        null_display_count = copy.deepcopy(result)
        null_display_count["display"]["displayModeChangeCount"] = None
        mutations.append(null_display_count)
        null_nominal_cadence = copy.deepcopy(result)
        null_nominal_cadence["display"]["nominalPeriodNs"] = None
        mutations.append(null_nominal_cadence)
        null_environment = copy.deepcopy(result)
        null_environment["environment"]["thermalState"] = None
        mutations.append(null_environment)
        null_eligibility = copy.deepcopy(result)
        null_eligibility["baselineEligibility"]["displayModeStable"] = None
        null_eligibility["baselineEligibility"]["eligibleFor120HzBaseline"] = None
        mutations.append(null_eligibility)

        for mutation in mutations:
            with self.subTest(mutation=mutation):
                self.assert_semantics_rejects(mutation)

    def test_completion_stages_require_complete_in_memory_result(self):
        for stage in ("json_encode", "output_write"):
            result = self.complete_failed_result(stage)
            self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

            unavailable_footprint = copy.deepcopy(result)
            unavailable_footprint["footprint"] = {
                "metric": "unavailable",
                "beforeWarmupBytes": None,
                "afterMeasurementBytes": None,
                "deltaBytes": None,
            }
            self.validator.validate_semantics(unavailable_footprint, "scroll", self.fixture_sha, 11)

            mutations = []
            failed_layout_shape = copy.deepcopy(self.failed_layout)
            failed_layout_shape["error"] = {"stage": stage, "message": f"{stage} failed"}
            mutations.append(failed_layout_shape)
            null_geometry = copy.deepcopy(result)
            null_geometry["scroll"]["contentHeightLogicalPx"] = None
            mutations.append(null_geometry)
            null_maximum_rate = copy.deepcopy(result)
            null_maximum_rate["display"]["maximumRefreshRateHz"] = None
            mutations.append(null_maximum_rate)
            null_display_count = copy.deepcopy(result)
            null_display_count["display"]["displayModeChangeCount"] = None
            mutations.append(null_display_count)
            null_nominal_cadence = copy.deepcopy(result)
            null_nominal_cadence["display"]["nominalPeriodNs"] = None
            mutations.append(null_nominal_cadence)
            null_accessibility_count = copy.deepcopy(result)
            null_accessibility_count["accessibility"]["queryPairCount"] = None
            mutations.append(null_accessibility_count)
            null_counter = copy.deepcopy(result)
            null_counter["counters"]["coreRelayoutAttemptDelta"] = None
            mutations.append(null_counter)
            null_invariant = copy.deepcopy(result)
            null_invariant["invariants"]["noCoreRelayoutDuringMeasurement"] = None
            mutations.append(null_invariant)
            null_environment = copy.deepcopy(result)
            null_environment["environment"]["lowPowerMode"] = None
            mutations.append(null_environment)
            null_eligibility = copy.deepcopy(result)
            null_eligibility["baselineEligibility"]["displayModeStable"] = None
            null_eligibility["baselineEligibility"]["eligibleFor120HzBaseline"] = None
            mutations.append(null_eligibility)

            for mutation in mutations:
                with self.subTest(stage=stage, mutation=mutation):
                    self.assert_semantics_rejects(mutation)

    def test_completion_stage_platform_and_profile_nullability(self):
        ios_scroll = self.complete_failed_result("json_encode")
        self.assertIsNone(ios_scroll["display"]["activeDisplayModeRefreshRateHz"])
        self.assertTrue(
            all(ios_scroll["invariants"][key] is None for key in self.validator.ACCESSIBILITY_INVARIANTS)
        )
        self.validator.validate_semantics(ios_scroll, "scroll", self.fixture_sha, 11)

        android_scroll = self.complete_failed_result("output_write")
        android_scroll["platform"]["name"] = "android"
        android_scroll["footprint"]["metric"] = "pss"
        android_scroll["display"].update(
            {
                "activeDisplayModeRefreshRateHz": 120.0,
                "cadenceSource": "display_mode",
                "scheduledPeriodNs": [],
                "displayModeId": [1, 1],
                "displayModeRefreshRateHz": [120.0, 120.0],
            }
        )
        self.validator.validate_semantics(android_scroll, "scroll", self.fixture_sha, 11)

        accessibility = self.valid_accessibility_result()
        accessibility["status"] = "failed"
        accessibility["error"] = {"stage": "json_encode", "message": "json_encode failed"}
        self.assertIsNone(accessibility["invariants"]["noAccessibilityExtractionInScrollProfile"])
        self.validator.validate_semantics(accessibility, "accessibility", self.fixture_sha, 11)

    def test_available_footprint_requires_exact_signed_64_bit_difference(self):
        valid = copy.deepcopy(self.passing)
        valid["footprint"].update(
            {
                "beforeWarmupBytes": 9_223_372_036_854_775_807,
                "afterMeasurementBytes": 0,
                "deltaBytes": -9_223_372_036_854_775_807,
            }
        )
        self.validator.validate_semantics(valid, "scroll", self.fixture_sha, 11)

        valid["footprint"].update(
            {
                "beforeWarmupBytes": 18_446_744_073_709_551_615,
                "afterMeasurementBytes": 18_446_744_073_709_551_615,
                "deltaBytes": 0,
            }
        )
        self.validator.validate_semantics(valid, "scroll", self.fixture_sha, 11)
        valid["footprint"].update(
            {
                "beforeWarmupBytes": 9_223_372_036_854_775_808,
                "afterMeasurementBytes": 0,
                "deltaBytes": -9_223_372_036_854_775_808,
            }
        )
        self.validator.validate_semantics(valid, "scroll", self.fixture_sha, 11)

        mutations = []
        wrong_delta = copy.deepcopy(self.passing)
        wrong_delta["footprint"]["deltaBytes"] += 1
        mutations.append(wrong_delta)
        oversized_ios_before = copy.deepcopy(self.passing)
        oversized_ios_before["footprint"].update(
            {
                "beforeWarmupBytes": 18_446_744_073_709_551_616,
                "afterMeasurementBytes": 18_446_744_073_709_551_616,
                "deltaBytes": 0,
            }
        )
        mutations.append(oversized_ios_before)
        oversized_android_before = self.valid_android_result()
        oversized_android_before["footprint"].update(
            {
                "beforeWarmupBytes": 9_223_372_036_854_775_808,
                "afterMeasurementBytes": 9_223_372_036_854_775_808,
                "deltaBytes": 0,
            }
        )
        mutations.append(oversized_android_before)
        oversized_delta = copy.deepcopy(self.passing)
        oversized_delta["footprint"]["deltaBytes"] = 9_223_372_036_854_775_808
        mutations.append(oversized_delta)
        for mutation in mutations:
            with self.subTest(footprint=mutation["footprint"]):
                self.assert_semantics_rejects(mutation)

    def test_launch_configuration_allows_unparsed_profile_fixture_and_configuration(self):
        result = copy.deepcopy(self.failed_layout)
        result["error"] = {"stage": "launch_configuration", "message": "invalid launch arguments"}
        result["profile"] = None
        result["fixture"] = {"name": None, "repetitions": None, "utf8Sha256": None}
        result["configuration"] = {
            "warmupDurationNs": None,
            "measureDurationNs": None,
            "scrollSpeedLogicalPxPerSecond": None,
            "accessibilityCadenceNs": None,
            "sampleCapacity": None,
        }
        self.validator.validate_semantics(result, "scroll", self.fixture_sha, 11)

    def test_post_launch_failures_require_parsed_configuration(self):
        result = copy.deepcopy(self.failed_layout)
        result["configuration"]["measureDurationNs"] = None
        self.assert_semantics_rejects(result)

    def test_failure_stage_minimum_data(self):
        missing_layout_provenance = copy.deepcopy(self.failed_layout)
        missing_layout_provenance["fixture"]["utf8Sha256"] = None
        self.assert_semantics_rejects(missing_layout_provenance)

        overflow_without_geometry = copy.deepcopy(self.failed_layout)
        overflow_without_geometry["error"] = {"stage": "sample_overflow", "message": "sample capacity exhausted"}
        overflow_without_geometry["display"]["sampleOverflowCount"] = 1
        self.assert_semantics_rejects(overflow_without_geometry)

        draw_without_counters = copy.deepcopy(self.failed_layout)
        draw_without_counters["error"] = {"stage": "draw", "message": "draw failed"}
        draw_without_counters["scroll"].update(
            {
                "viewportWidthLogicalPx": 390.0,
                "viewportHeightLogicalPx": 844.0,
                "contentHeightLogicalPx": 5000.0,
                "startOffsetLogicalPx": 0.0,
                "endOffsetLogicalPx": 0.0,
                "absoluteDistanceLogicalPx": 0.0,
            }
        )
        self.assert_semantics_rejects(draw_without_counters)

    def test_baseline_eligibility_is_exact_conjunction(self):
        for key in (
            "physicalDevice",
            "lowPowerModeDisabled",
            "cleanGitTree",
            "displayModeStable",
            "requestedOrScheduledCadenceAtLeast115Hz",
        ):
            result = copy.deepcopy(self.passing)
            result["baselineEligibility"][key] = False
            with self.subTest(key=key):
                self.assert_semantics_rejects(result)

    def test_dirty_tree_cannot_be_baseline_eligible(self):
        result = copy.deepcopy(self.passing)
        result["build"]["gitTreeState"] = "dirty"
        self.assert_semantics_rejects(result)

    def test_expected_profile_fixture_abi_and_build_provenance(self):
        cases = []
        wrong_profile = copy.deepcopy(self.passing)
        wrong_profile["profile"] = "accessibility"
        cases.append((wrong_profile, "scroll", self.fixture_sha, 11))
        wrong_fixture = copy.deepcopy(self.passing)
        wrong_fixture["fixture"]["utf8Sha256"] = "0" * 64
        cases.append((wrong_fixture, "scroll", self.fixture_sha, 11))
        wrong_abi = copy.deepcopy(self.passing)
        wrong_abi["build"]["ffiAbiVersion"] = 7
        cases.append((wrong_abi, "scroll", self.fixture_sha, 11))
        empty_revision = copy.deepcopy(self.passing)
        empty_revision["build"]["gitRevision"] = ""
        cases.append((empty_revision, "scroll", self.fixture_sha, 11))
        unknown_tree = copy.deepcopy(self.passing)
        unknown_tree["build"]["gitTreeState"] = "unknown"
        cases.append((unknown_tree, "scroll", self.fixture_sha, 11))
        wrong_harness = copy.deepcopy(self.passing)
        wrong_harness["build"]["profileHarnessVersion"] = 2
        cases.append((wrong_harness, "scroll", self.fixture_sha, 11))

        for result, profile, fixture_sha, abi in cases:
            with self.subTest(result=result):
                with self.assertRaises(self.validator.ValidationError):
                    self.validator.validate_semantics(result, profile, fixture_sha, abi)

    def test_configuration_capacity_duration_and_accessibility_cadence(self):
        wrong_capacity = copy.deepcopy(self.passing)
        wrong_capacity["configuration"]["sampleCapacity"] = 2945
        self.assert_semantics_rejects(wrong_capacity)

        too_long = copy.deepcopy(self.passing)
        too_long["configuration"].update(
            {"warmupDurationNs": 20000000000, "measureDurationNs": 11000000000, "sampleCapacity": 7504}
        )
        self.assert_semantics_rejects(too_long)

        accessibility = self.valid_accessibility_result()
        accessibility["configuration"]["measureDurationNs"] = 1000000000
        accessibility["configuration"]["sampleCapacity"] = 784
        self.assert_semantics_rejects(accessibility, profile="accessibility")


if __name__ == "__main__":
    unittest.main()
