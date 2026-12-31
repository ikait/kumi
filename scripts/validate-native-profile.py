#!/usr/bin/env python3
import argparse
import json
import math
import pathlib
import re
import sys


class ValidationError(ValueError):
    pass


IOS_LONG_XHTML_HELPER = """    public static func longXhtmlFixture(repetitions: Int = 64) -> String {
        let count = max(repetitions, 1)
        let body = Array(repeating: sampleXhtmlParagraph, count: count).joined()
        return "<html><body>\\(body)</body></html>"
    }"""

ANDROID_LONG_XHTML_HELPER = """        fun longXhtmlFixture(repetitions: Int = 64): String {
            val body = buildString {
                repeat(repetitions.coerceAtLeast(1)) {
                    append(sampleXhtmlParagraph)
                }
            }
            return "<html><body>$body</body></html>"
        }"""


def load_json(path):
    def reject_constant(value):
        raise ValueError(f"non-finite JSON constant is not allowed: {value}")

    def reject_duplicate_keys(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError(f"duplicate JSON object key is not allowed: {key}")
            result[key] = value
        return result

    with open(path, encoding="utf-8") as stream:
        return json.load(
            stream,
            parse_constant=reject_constant,
            object_pairs_hook=reject_duplicate_keys,
        )


def _json_type_matches(instance, expected_type):
    if expected_type == "null":
        return instance is None
    if expected_type == "boolean":
        return isinstance(instance, bool)
    if expected_type == "integer":
        if isinstance(instance, bool):
            return False
        if isinstance(instance, int):
            return True
        return isinstance(instance, float) and math.isfinite(instance) and instance.is_integer()
    if expected_type == "number":
        if isinstance(instance, bool):
            return False
        if isinstance(instance, int):
            return True
        return isinstance(instance, float) and math.isfinite(instance)
    if expected_type == "string":
        return isinstance(instance, str)
    if expected_type == "array":
        return isinstance(instance, list)
    if expected_type == "object":
        return isinstance(instance, dict)
    raise ValidationError(f"unsupported schema type: {expected_type}")


def _json_equal(left, right):
    if isinstance(left, bool) or isinstance(right, bool):
        return type(left) is type(right) and left == right
    if left is None or right is None:
        return left is right
    if isinstance(left, (int, float)) and isinstance(right, (int, float)):
        return left == right
    return type(left) is type(right) and left == right


def native_fixture_bytes_from_sources(ios_source, android_source):
    ios_helper = re.search(
        r"(?ms)^    public static func longXhtmlFixture\(repetitions: Int = 64\) -> String \{.*?^    \}",
        ios_source,
    )
    android_helper = re.search(
        r"(?ms)^        fun longXhtmlFixture\(repetitions: Int = 64\): String \{.*?^        \}",
        android_source,
    )
    _require(ios_helper is not None, "iOS longXhtmlFixture declaration is missing")
    _require(android_helper is not None, "Android longXhtmlFixture declaration is missing")
    _require(ios_helper.group(0) == IOS_LONG_XHTML_HELPER, "iOS longXhtmlFixture implementation changed")
    _require(
        android_helper.group(0) == ANDROID_LONG_XHTML_HELPER,
        "Android longXhtmlFixture implementation changed",
    )

    ios_paragraph = re.search(
        r'public static let sampleXhtmlParagraph = """\n\s*(<p>.*?</p>)\n\s*"""',
        ios_source,
    )
    android_paragraph = re.search(
        r'const val sampleXhtmlParagraph =\s*\n\s*"""(<p>.*?</p>)"""',
        android_source,
    )
    _require(ios_paragraph is not None, "iOS sample XHTML paragraph is missing")
    _require(android_paragraph is not None, "Android sample XHTML paragraph is missing")
    ios_bytes = ("<html><body>" + ios_paragraph.group(1) * 64 + "</body></html>").encode("utf-8")
    android_bytes = ("<html><body>" + android_paragraph.group(1) * 64 + "</body></html>").encode("utf-8")
    return ios_bytes, android_bytes


def validate_schema(instance, schema, path="$", root_schema=None):
    if not isinstance(schema, dict):
        raise ValidationError(f"{path}: schema must be an object")
    if root_schema is None:
        root_schema = schema

    expected_types = schema.get("type")
    if expected_types is not None:
        if isinstance(expected_types, str):
            expected_types = [expected_types]
        if not any(_json_type_matches(instance, expected) for expected in expected_types):
            raise ValidationError(f"{path}: expected type {expected_types}, got {type(instance).__name__}")

    if "enum" in schema and not any(_json_equal(instance, allowed) for allowed in schema["enum"]):
        raise ValidationError(f"{path}: value is not in enum")
    if "const" in schema and not _json_equal(instance, schema["const"]):
        raise ValidationError(f"{path}: value does not equal const")

    if isinstance(instance, dict):
        required = schema.get("required", [])
        missing = [name for name in required if name not in instance]
        if missing:
            raise ValidationError(f"{path}: missing required properties: {', '.join(missing)}")

        properties = schema.get("properties", {})
        for name, value in instance.items():
            if name in properties:
                validate_schema(value, properties[name], f"{path}.{name}", root_schema)
            elif schema.get("additionalProperties") is False:
                raise ValidationError(f"{path}: additional property is not allowed: {name}")

    if isinstance(instance, list):
        if "maxItems" in schema and len(instance) > schema["maxItems"]:
            raise ValidationError(f"{path}: array has more than {schema['maxItems']} items")
        if "items" in schema:
            for index, value in enumerate(instance):
                validate_schema(value, schema["items"], f"{path}[{index}]", root_schema)

    if "pattern" in schema and isinstance(instance, str):
        if re.search(schema["pattern"], instance) is None:
            raise ValidationError(f"{path}: string does not match pattern {schema['pattern']}")

    if "minimum" in schema and instance is not None:
        if isinstance(instance, bool) or not isinstance(instance, (int, float)):
            raise ValidationError(f"{path}: minimum applies to a number")
        if isinstance(instance, float) and not math.isfinite(instance):
            raise ValidationError(f"{path}: value is not finite")
        if instance < schema["minimum"]:
            raise ValidationError(f"{path}: value is less than minimum {schema['minimum']}")


def _require(condition, message):
    if not condition:
        raise ValidationError(message)


def _all_non_null(mapping, keys):
    return all(mapping.get(key) is not None for key in keys)


def _integer_value(value, path):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValidationError(f"{path}: expected an integer")
    if isinstance(value, float) and (not math.isfinite(value) or not value.is_integer()):
        raise ValidationError(f"{path}: expected an integer")
    return int(value)


def _nearest_rank(sorted_values, percentile):
    rank = (percentile * len(sorted_values) + 99) // 100
    return sorted_values[max(rank, 1) - 1]


def _summary_milliseconds(samples, path):
    values = sorted(_integer_value(value, f"{path}[{index}]") for index, value in enumerate(samples))
    return {
        "p50": _nearest_rank(values, 50) / 1_000_000,
        "p95": _nearest_rank(values, 95) / 1_000_000,
        "p99": _nearest_rank(values, 99) / 1_000_000,
        "max": values[-1] / 1_000_000,
    }


def _validate_summary(samples, overflow_count, summary, path):
    should_exist = bool(samples) and overflow_count == 0
    _require(
        (summary is not None) == should_exist,
        f"{path}: summary must be present exactly for non-empty, untruncated samples",
    )
    if should_exist:
        _require(
            summary == _summary_milliseconds(samples, path),
            f"{path}: summary must exactly match nearest-rank raw samples",
        )


def _missed_periods(interval_ns, expected_period_ns):
    quotient, remainder = divmod(interval_ns, expected_period_ns)
    rounded_periods = quotient + (remainder >= (expected_period_ns + 1) // 2)
    return max(0, rounded_periods - 1)


def _rounded_period_ns(refresh_rate_hz, path):
    _require(
        isinstance(refresh_rate_hz, (int, float))
        and not isinstance(refresh_rate_hz, bool)
        and math.isfinite(refresh_rate_hz)
        and refresh_rate_hz > 0,
        f"{path}: refresh rate must be finite and positive",
    )
    period = 1_000_000_000 / refresh_rate_hz
    _require(math.isfinite(period), f"{path}: derived period is not finite")
    rounded = math.floor(period + 0.5)
    _require(1 <= rounded <= (1 << 64) - 1, f"{path}: derived period is outside UInt64")
    return rounded


def _validate_derived_cadence(result):
    display = result["display"]
    platform = result["platform"]["name"]
    intervals = [
        _integer_value(value, f"$.display.callbackIntervalNs[{index}]")
        for index, value in enumerate(display["callbackIntervalNs"])
    ]

    if platform == "ios":
        scheduled = [
            _integer_value(value, f"$.display.scheduledPeriodNs[{index}]")
            for index, value in enumerate(display["scheduledPeriodNs"])
        ]
        _require(all(value > 0 for value in scheduled), "$.display.scheduledPeriodNs: values must be positive")
        expected_nominal = _nearest_rank(sorted(scheduled), 50) if scheduled else None
        expected_missed = None
        if intervals:
            expected_missed = sum(
                _missed_periods(interval, scheduled[index])
                for index, interval in enumerate(intervals)
            )
        expected_reason = None
    else:
        if not display["callbackStartOffsetNs"]:
            expected_nominal = None
            expected_missed = None
            expected_reason = None
        else:
            active_rate = display["activeDisplayModeRefreshRateHz"]
            mode_ids = display["displayModeId"]
            mode_rates = display["displayModeRefreshRateHz"]
            _rounded_period_ns(active_rate, "$.display.activeDisplayModeRefreshRateHz")
            _require(
                all(isinstance(rate, (int, float)) and not isinstance(rate, bool) and math.isfinite(rate) and rate > 0 for rate in mode_rates),
                "$.display.displayModeRefreshRateHz: values must be finite and positive",
            )
            mode_changed = (
                len(set(mode_ids)) > 1
                or len(set(mode_rates)) > 1
                or mode_rates[0] != active_rate
            )
            if mode_changed:
                expected_nominal = None
                expected_missed = None
                expected_reason = "mode_changed"
            else:
                expected_nominal = _rounded_period_ns(
                    active_rate, "$.display.activeDisplayModeRefreshRateHz"
                )
                observed_rate = display["observedEffectiveRefreshRateHz"]
                if observed_rate is None:
                    cadence_agrees = False
                else:
                    observed_period = _rounded_period_ns(
                        observed_rate, "$.display.observedEffectiveRefreshRateHz"
                    )
                    cadence_agrees = abs(observed_period - expected_nominal) * 10 <= expected_nominal
                if cadence_agrees:
                    expected_missed = sum(
                        _missed_periods(interval, expected_nominal) for interval in intervals
                    )
                    expected_reason = None
                else:
                    expected_missed = None
                    expected_reason = "cadence_mismatch"

    reported_nominal = display["nominalPeriodNs"]
    if reported_nominal is not None:
        reported_nominal = _integer_value(reported_nominal, "$.display.nominalPeriodNs")
    reported_missed = display["estimatedMissedPeriods"]
    if reported_missed is not None:
        reported_missed = _integer_value(reported_missed, "$.display.estimatedMissedPeriods")
    _require(
        reported_nominal == expected_nominal
        and reported_missed == expected_missed
        and display["missedEstimateUnavailableReason"] == expected_reason,
        "$.display: reported cadence metrics do not match raw observations",
    )


def _validate_display_cardinality(result):
    platform = result["platform"]["name"]
    display = result["display"]
    callback_count = len(display["callbackStartOffsetNs"])
    interval_count = len(display["callbackIntervalNs"])
    _require(
        interval_count == max(0, callback_count - 1),
        "$.display.callbackIntervalNs: expected one fewer interval than callback starts",
    )

    if platform == "ios":
        _require(
            len(display["scheduledPeriodNs"]) == callback_count,
            "$.display.scheduledPeriodNs: iOS requires one scheduled period per callback",
        )
        _require(not display["displayModeId"], "$.display.displayModeId: iOS array must be empty")
        _require(
            not display["displayModeRefreshRateHz"],
            "$.display.displayModeRefreshRateHz: iOS array must be empty",
        )
        _require(
            display["activeDisplayModeRefreshRateHz"] is None,
            "$.display.activeDisplayModeRefreshRateHz: iOS value must be null",
        )
    else:
        _require(not display["scheduledPeriodNs"], "$.display.scheduledPeriodNs: Android array must be empty")
        _require(
            len(display["displayModeId"]) == callback_count,
            "$.display.displayModeId: Android requires one mode id per callback",
        )
        _require(
            len(display["displayModeRefreshRateHz"]) == callback_count,
            "$.display.displayModeRefreshRateHz: Android requires one mode rate per callback",
        )


def _validate_sample_cardinality(result):
    scroll = result["scroll"]
    _require(
        len(scroll["drawStartOffsetNs"]) == len(scroll["drawDurationNs"]),
        "$.scroll: draw start and duration arrays must have equal length",
    )
    _require(
        len(scroll["visibleLookupStartOffsetNs"]) == len(scroll["visibleLookupDurationNs"]),
        "$.scroll: lookup start and duration arrays must have equal length",
    )

    accessibility = result["accessibility"]
    query_count = accessibility["queryPairCount"]
    expected_count = (
        0 if query_count is None else _integer_value(query_count, "$.accessibility.queryPairCount")
    )
    pair_keys = (
        "queryPairStartOffsetNs",
        "firstQueryDurationNs",
        "cachedQueryDurationNs",
        "itemCount",
        "firstQueryExtractionDelta",
        "cachedQueryExtractionDelta",
    )
    for key in pair_keys:
        _require(
            len(accessibility[key]) == expected_count,
            f"$.accessibility.{key}: array must atomically match queryPairCount",
        )


def _derive_draw_quarter_counts(result):
    starts = result["scroll"]["drawStartOffsetNs"]
    measure_duration_ns = result["configuration"]["measureDurationNs"]
    if measure_duration_ns is None:
        _require(not starts, "$.scroll.drawStartOffsetNs: measurement duration is unavailable")
        return None
    measure_duration_ns = _integer_value(measure_duration_ns, "$.configuration.measureDurationNs")

    counts = [0, 0, 0, 0]
    for index, raw_start in enumerate(starts):
        start = _integer_value(raw_start, f"$.scroll.drawStartOffsetNs[{index}]")
        _require(
            0 <= start < measure_duration_ns,
            f"$.scroll.drawStartOffsetNs[{index}]: must be inside the measurement interval",
        )
        counts[start * 4 // measure_duration_ns] += 1
    return counts


def _validate_draw_quarters(result):
    reported = result["scroll"]["drawCountByQuarter"]
    derived = _derive_draw_quarter_counts(result)
    if reported or result["scroll"]["drawStartOffsetNs"]:
        _require(
            reported == derived,
            "$.scroll.drawCountByQuarter: must match counts derived from draw start offsets",
        )


def _validate_summaries(result):
    display = result["display"]
    scroll = result["scroll"]
    accessibility = result["accessibility"]
    _validate_summary(
        display["callbackIntervalNs"], display["sampleOverflowCount"], display["summaryMs"], "$.display.summaryMs"
    )
    _validate_summary(
        scroll["drawDurationNs"],
        scroll["drawSampleOverflowCount"],
        scroll["drawSummaryMs"],
        "$.scroll.drawSummaryMs",
    )
    _validate_summary(
        scroll["visibleLookupDurationNs"],
        scroll["visibleLookupSampleOverflowCount"],
        scroll["visibleLookupSummaryMs"],
        "$.scroll.visibleLookupSummaryMs",
    )
    _validate_summary(
        accessibility["firstQueryDurationNs"],
        accessibility["sampleOverflowCount"],
        accessibility["firstQuerySummaryMs"],
        "$.accessibility.firstQuerySummaryMs",
    )
    _validate_summary(
        accessibility["cachedQueryDurationNs"],
        accessibility["sampleOverflowCount"],
        accessibility["cachedQuerySummaryMs"],
        "$.accessibility.cachedQuerySummaryMs",
    )


COMMON_INVARIANTS = (
    "noCoreRelayoutDuringMeasurement",
    "noHostShapingDuringMeasurement",
    "noVisibleBufferGrowthAfterWarmup",
    "displayAndDrawSamplesPresent",
    "drawPresentInEveryQuarter",
    "drawToCallbackRatioAtLeastHalf",
    "scrollDistancePositive",
)
SCROLL_INVARIANTS = ("noAccessibilityExtractionInScrollProfile",)
ACCESSIBILITY_INVARIANTS = (
    "accessibilityPairsPresentInEveryQuarter",
    "firstQueriesExtractOneNonEmptyTree",
    "cachedQueriesReuseExtraction",
)


def _applicable_invariant_names(profile):
    return COMMON_INVARIANTS + (SCROLL_INVARIANTS if profile == "scroll" else ACCESSIBILITY_INVARIANTS)


def _validate_invariant_nullability(result):
    invariants = result["invariants"]
    if result["profile"] is None:
        _require(all(value is None for value in invariants.values()), "$.invariants: unparsed profile requires null values")
    elif result["profile"] == "scroll":
        for key in ACCESSIBILITY_INVARIANTS:
            _require(invariants[key] is None, f"$.invariants.{key}: must be null for scroll")
    elif result["profile"] == "accessibility":
        for key in SCROLL_INVARIANTS:
            _require(invariants[key] is None, f"$.invariants.{key}: must be null for accessibility")


def _validate_reported_boolean(mapping, key, expected, path):
    reported = mapping[key]
    if reported is not None:
        _require(expected is not None and reported is expected, f"{path}.{key}: contradicts raw result data")


def _query_pairs_cover_every_quarter(starts, measure_duration_ns):
    if measure_duration_ns is None:
        return None
    measure_duration_ns = _integer_value(measure_duration_ns, "$.configuration.measureDurationNs")
    if measure_duration_ns <= 0:
        return None
    covered = set()
    for index, raw_start in enumerate(starts):
        start = _integer_value(raw_start, f"$.accessibility.queryPairStartOffsetNs[{index}]")
        if 0 <= start < measure_duration_ns:
            covered.add(start * 4 // measure_duration_ns)
    return covered == {0, 1, 2, 3}


def _validate_derived_invariants(result):
    invariants = result["invariants"]
    counters = result["counters"]
    display = result["display"]
    scroll = result["scroll"]
    accessibility = result["accessibility"]
    path = "$.invariants"

    counter_invariants = (
        ("noCoreRelayoutDuringMeasurement", counters["coreRelayoutAttemptDelta"]),
        ("noHostShapingDuringMeasurement", counters["hostShaperInvocationDelta"]),
        ("noVisibleBufferGrowthAfterWarmup", counters["visibleBufferResizeDelta"]),
    )
    for key, count in counter_invariants:
        _validate_reported_boolean(invariants, key, None if count is None else count == 0, path)

    callback_count = len(display["callbackStartOffsetNs"])
    draw_count = len(scroll["drawDurationNs"])
    _validate_reported_boolean(
        invariants,
        "displayAndDrawSamplesPresent",
        callback_count > 0 and draw_count > 0,
        path,
    )
    draw_quarter_counts = _derive_draw_quarter_counts(result)
    _validate_reported_boolean(
        invariants,
        "drawPresentInEveryQuarter",
        None if draw_quarter_counts is None else all(count > 0 for count in draw_quarter_counts),
        path,
    )
    _validate_reported_boolean(
        invariants,
        "drawToCallbackRatioAtLeastHalf",
        callback_count > 0 and draw_count * 2 >= callback_count,
        path,
    )
    distance = scroll["absoluteDistanceLogicalPx"]
    _validate_reported_boolean(
        invariants,
        "scrollDistancePositive",
        None if distance is None else distance > 0,
        path,
    )

    if result["profile"] == "scroll":
        extraction_count = accessibility["extractionAttemptDelta"]
        _validate_reported_boolean(
            invariants,
            "noAccessibilityExtractionInScrollProfile",
            None if extraction_count is None else extraction_count == 0,
            path,
        )
    elif result["profile"] == "accessibility":
        _validate_reported_boolean(
            invariants,
            "accessibilityPairsPresentInEveryQuarter",
            _query_pairs_cover_every_quarter(
                accessibility["queryPairStartOffsetNs"],
                result["configuration"]["measureDurationNs"],
            ),
            path,
        )
        item_counts = accessibility["itemCount"]
        first_deltas = accessibility["firstQueryExtractionDelta"]
        cached_deltas = accessibility["cachedQueryExtractionDelta"]
        _validate_reported_boolean(
            invariants,
            "firstQueriesExtractOneNonEmptyTree",
            bool(item_counts)
            and all(item_count > 0 and delta == 1 for item_count, delta in zip(item_counts, first_deltas)),
            path,
        )
        _validate_reported_boolean(
            invariants,
            "cachedQueriesReuseExtraction",
            bool(cached_deltas) and all(delta == 0 for delta in cached_deltas),
            path,
        )


def _overflow_counts(result):
    return (
        result["display"]["sampleOverflowCount"],
        result["scroll"]["drawSampleOverflowCount"],
        result["scroll"]["visibleLookupSampleOverflowCount"],
        result["accessibility"]["sampleOverflowCount"],
    )


def _validate_overflow_stage(result):
    positive_overflow = any(count is not None and count > 0 for count in _overflow_counts(result))
    error = result["error"]
    stage = None if error is None else error["stage"]
    if positive_overflow:
        _require(stage == "sample_overflow", "positive sample overflow requires sample_overflow stage")
    if stage == "sample_overflow":
        _require(positive_overflow, "sample_overflow requires a positive owning overflow count")


def _validate_status(result):
    status = result["status"]
    error = result["error"]
    applicable_values = [result["invariants"][key] for key in _applicable_invariant_names(result["profile"])]
    overflow_counts = _overflow_counts(result)

    if status == "passed":
        _require(error is None, "$.error: passed result must have null error")
        _require(all(value is True for value in applicable_values), "$.invariants: every applicable invariant must be true")
        _require(all(count == 0 for count in overflow_counts), "sample overflow counts must all be zero for passed result")
        _validate_complete_result(result, "passed result")
    else:
        _require(error is not None, "$.error: failed result requires an error")


def _geometry_is_complete(result):
    return _all_non_null(
        result["scroll"],
        (
            "viewportWidthLogicalPx",
            "viewportHeightLogicalPx",
            "contentHeightLogicalPx",
            "startOffsetLogicalPx",
            "endOffsetLogicalPx",
            "absoluteDistanceLogicalPx",
        ),
    )


def _has_raw_samples(result):
    return any(
        result["display"][key]
        for key in ("callbackStartOffsetNs", "callbackIntervalNs", "scheduledPeriodNs", "displayModeId")
    ) or any(
        result["scroll"][key]
        for key in ("drawStartOffsetNs", "drawDurationNs", "visibleLookupStartOffsetNs", "visibleLookupDurationNs")
    ) or bool(result["accessibility"]["queryPairStartOffsetNs"])


def _validate_complete_display(result, stage):
    display = result["display"]
    _require(
        _all_non_null(
            display,
            (
                "maximumRefreshRateHz",
                "observedEffectiveRefreshRateHz",
                "cadenceSource",
                "displayModeChangeCount",
                "sampleOverflowCount",
            ),
        ),
        f"{stage} requires completed display metadata",
    )

    callback_count = len(display["callbackStartOffsetNs"])
    if result["platform"]["name"] == "ios":
        _require(display["cadenceSource"] == "target_timestamp", f"{stage} requires iOS target timestamp cadence")
        if callback_count:
            _require(display["nominalPeriodNs"] is not None, f"{stage} requires iOS nominal cadence")
        _require(display["estimatedMissedPeriods"] is not None, f"{stage} requires iOS missed-period result")
        _require(
            display["missedEstimateUnavailableReason"] is None,
            f"{stage} does not allow an iOS missed-estimate reason",
        )
    else:
        _require(display["cadenceSource"] == "display_mode", f"{stage} requires Android display-mode cadence")
        _require(
            display["activeDisplayModeRefreshRateHz"] is not None,
            f"{stage} requires Android active display mode rate",
        )
        if callback_count and display["displayModeChangeCount"] == 0:
            _require(display["nominalPeriodNs"] is not None, f"{stage} requires Android nominal cadence")
        estimate = display["estimatedMissedPeriods"]
        reason = display["missedEstimateUnavailableReason"]
        if display["displayModeChangeCount"] > 0:
            _require(
                estimate is None and reason == "mode_changed",
                f"{stage} requires mode_changed when Android display mode changes",
            )
        else:
            _require(
                (estimate is not None and reason is None)
                or (estimate is None and reason == "cadence_mismatch"),
                f"{stage} requires an Android missed-period result or cadence_mismatch",
            )


def _validate_complete_result(result, stage):
    _require(_geometry_is_complete(result), f"{stage} requires complete scroll geometry")
    _require(len(result["scroll"]["drawCountByQuarter"]) == 4, f"{stage} requires four draw quarters")
    _require(_all_non_null(result["environment"], result["environment"]), f"{stage} requires environment metadata")
    _require(_all_non_null(result["counters"], result["counters"]), f"{stage} requires counters")
    _require(
        all(count == 0 for count in _overflow_counts(result)),
        f"{stage} requires complete, untruncated samples",
    )
    _require(
        result["accessibility"]["queryPairCount"] is not None,
        f"{stage} requires a query pair count",
    )
    _require(
        result["accessibility"]["extractionAttemptDelta"] is not None,
        f"{stage} requires the accessibility extraction counter",
    )

    applicable = _applicable_invariant_names(result["profile"])
    _require(
        all(result["invariants"][key] is not None for key in applicable),
        f"{stage} requires every applicable invariant",
    )
    _require(
        _all_non_null(result["baselineEligibility"], result["baselineEligibility"]),
        f"{stage} requires completed baseline eligibility",
    )
    _validate_complete_display(result, stage)


def _validate_workload_integrity_failure(result):
    _validate_complete_result(result, "workload_integrity")
    applicable = _applicable_invariant_names(result["profile"])
    false_names = {key for key in applicable if result["invariants"][key] is False}
    _require(false_names, "workload_integrity requires at least one false invariant")
    message_names = set(re.findall(r"[A-Za-z][A-Za-z0-9]*", result["error"]["message"]))
    mentioned_invariants = message_names.intersection(result["invariants"])
    _require(
        mentioned_invariants == false_names,
        "workload_integrity message must list exactly the stable JSON names of false invariants",
    )


def _validate_failure_stage(result):
    if result["error"] is None:
        return
    stage = result["error"]["stage"]
    fixture = result["fixture"]
    configuration = result["configuration"]

    if stage != "launch_configuration":
        _require(result["profile"] is not None, f"{stage} requires a parsed profile")
        _require(_all_non_null(fixture, fixture), f"{stage} requires fixture provenance")
        _require(_all_non_null(configuration, configuration), f"{stage} requires parsed configuration")
    if stage == "sample_overflow":
        _require(_geometry_is_complete(result), "sample_overflow requires scroll geometry")
        # Warm-up cadence is display-owned but is intentionally not exported as measurement data.
        _require(
            _has_raw_samples(result) or result["display"]["sampleOverflowCount"] > 0,
            "sample_overflow requires partial raw samples or a warm-up display overflow",
        )
    elif stage in ("draw", "accessibility_query"):
        _require(_geometry_is_complete(result), f"{stage} requires scroll geometry")
        _require(_has_raw_samples(result), f"{stage} requires partial raw samples")
        _require(_all_non_null(result["counters"], result["counters"]), f"{stage} requires captured counters")
        _require(
            result["accessibility"]["extractionAttemptDelta"] is not None,
            f"{stage} requires the accessibility extraction counter",
        )
    elif stage == "workload_integrity":
        _validate_workload_integrity_failure(result)
    elif stage in ("json_encode", "output_write"):
        _validate_complete_result(result, stage)


def _derive_display_mode_stable(result):
    display = result["display"]
    change_count = display["displayModeChangeCount"]
    if change_count is None:
        return None
    if result["platform"]["name"] == "ios":
        return change_count == 0

    mode_ids = display["displayModeId"]
    mode_rates = display["displayModeRefreshRateHz"]
    active_rate = display["activeDisplayModeRefreshRateHz"]
    if active_rate is None:
        return None
    if not mode_ids or not mode_rates:
        return False
    return (
        change_count == 0
        and all(mode_id == mode_ids[0] for mode_id in mode_ids)
        and all(rate == mode_rates[0] for rate in mode_rates)
        and mode_rates[0] == active_rate
    )


def _derive_cadence_eligibility(result, display_mode_stable):
    display = result["display"]
    if display["cadenceSource"] is None:
        return None
    if result["platform"]["name"] == "ios":
        raw_scheduled_periods = display["scheduledPeriodNs"]
        if not raw_scheduled_periods:
            return False
        scheduled_periods = [
            _integer_value(value, f"$.display.scheduledPeriodNs[{index}]")
            for index, value in enumerate(raw_scheduled_periods)
        ]
        fast_periods = sum(
            0 < period_ns and period_ns * 115 <= 1_000_000_000
            for period_ns in scheduled_periods
        )
        return fast_periods * 100 >= len(scheduled_periods) * 95

    active_rate = display["activeDisplayModeRefreshRateHz"]
    if active_rate is None or display_mode_stable is None:
        return None
    requested_rate = display["requestedFrameRateRangeHz"]["preferred"]
    requested_rate_eligible = requested_rate is None or requested_rate >= 115.0
    return display_mode_stable and active_rate >= 115.0 and requested_rate_eligible


def _validate_baseline_eligibility(result):
    eligibility = result["baselineEligibility"]
    keys = (
        "physicalDevice",
        "lowPowerModeDisabled",
        "cleanGitTree",
        "displayModeStable",
        "requestedOrScheduledCadenceAtLeast115Hz",
    )
    display_mode_stable = _derive_display_mode_stable(result)
    expected_values = {
        "physicalDevice": not result["platform"]["isSimulatorOrEmulator"],
        "lowPowerModeDisabled": (
            None if result["environment"]["lowPowerMode"] is None else not result["environment"]["lowPowerMode"]
        ),
        "cleanGitTree": result["build"]["gitTreeState"] == "clean",
        "displayModeStable": display_mode_stable,
        "requestedOrScheduledCadenceAtLeast115Hz": _derive_cadence_eligibility(result, display_mode_stable),
    }
    for key, expected in expected_values.items():
        _validate_reported_boolean(eligibility, key, expected, "$.baselineEligibility")

    values = [eligibility[key] for key in keys]
    expected = None if any(value is None for value in values) else all(values)
    _require(
        eligibility["eligibleFor120HzBaseline"] is expected,
        "$.baselineEligibility.eligibleFor120HzBaseline: must equal the eligibility conjunction",
    )
    if result["build"]["gitTreeState"] == "dirty":
        _require(
            eligibility["eligibleFor120HzBaseline"] is not True,
            "dirty Git tree can never be eligible for a 120Hz baseline",
        )


def _validate_provenance(result, expected_profile, expected_fixture_sha, expected_abi):
    error = result["error"]
    is_launch_failure = error is not None and error["stage"] == "launch_configuration"
    profile = result["profile"]
    fixture = result["fixture"]
    _require(
        profile == expected_profile or (is_launch_failure and profile is None),
        "$.profile: does not match requested profile",
    )
    _require(
        fixture["name"] == "long-xhtml-horizontal" or (is_launch_failure and fixture["name"] is None),
        "$.fixture.name: unexpected fixture",
    )
    _require(
        fixture["repetitions"] == 64 or (is_launch_failure and fixture["repetitions"] is None),
        "$.fixture.repetitions: expected 64",
    )
    _require(
        fixture["utf8Sha256"] == expected_fixture_sha
        or (is_launch_failure and fixture["utf8Sha256"] is None),
        "$.fixture.utf8Sha256: unexpected digest",
    )
    _require(result["build"]["ffiAbiVersion"] == expected_abi, "$.build.ffiAbiVersion: unexpected ABI")
    _require(
        re.fullmatch(r"[0-9a-f]{40}", result["build"]["gitRevision"] or "") is not None,
        "$.build.gitRevision: expected a full commit revision",
    )
    _require(result["build"]["gitTreeState"] in ("clean", "dirty"), "$.build.gitTreeState: unknown state")
    _require(bool(result["build"]["appVersion"]), "$.build.appVersion: must be non-empty")
    _require(bool(result["build"]["buildConfiguration"]), "$.build.buildConfiguration: must be non-empty")
    _require(result["build"]["profileHarnessVersion"] == 1, "$.build.profileHarnessVersion: expected version 1")


def _validate_configuration(result):
    error = result["error"]
    if error is not None and error["stage"] == "launch_configuration":
        return

    configuration = result["configuration"]
    _require(_all_non_null(configuration, configuration), "$.configuration: parsed values must be present")
    warmup_ns = _integer_value(configuration["warmupDurationNs"], "$.configuration.warmupDurationNs")
    measure_ns = _integer_value(configuration["measureDurationNs"], "$.configuration.measureDurationNs")
    cadence_ns = _integer_value(configuration["accessibilityCadenceNs"], "$.configuration.accessibilityCadenceNs")
    sample_capacity = _integer_value(configuration["sampleCapacity"], "$.configuration.sampleCapacity")
    total_ns = warmup_ns + measure_ns
    _require(
        warmup_ns > 0
        and measure_ns > 0
        and configuration["scrollSpeedLogicalPxPerSecond"] > 0
        and cadence_ns > 0,
        "$.configuration: durations, speed, and cadence must be positive",
    )
    _require(total_ns <= 30_000_000_000, "$.configuration: total duration exceeds 30 seconds")
    expected_capacity = (total_ns * 240 + 999_999_999) // 1_000_000_000 + 64
    _require(
        sample_capacity == expected_capacity and expected_capacity <= 8192,
        "$.configuration.sampleCapacity: does not match the bounded deterministic capacity",
    )
    if result["profile"] == "accessibility":
        _require(
            measure_ns >= 8 * cadence_ns,
            "$.configuration.measureDurationNs: accessibility requires at least eight cadence periods",
        )


def _validate_footprint(result):
    footprint = result["footprint"]
    values = (footprint["beforeWarmupBytes"], footprint["afterMeasurementBytes"], footprint["deltaBytes"])
    if footprint["metric"] == "unavailable":
        _require(all(value is None for value in values), "unavailable footprint requires null values")
    else:
        _require(all(value is not None for value in values), "available footprint requires all values")
        expected_metric = "phys_footprint" if result["platform"]["name"] == "ios" else "pss"
        _require(footprint["metric"] == expected_metric, "$.footprint.metric: does not match platform")
        before = _integer_value(footprint["beforeWarmupBytes"], "$.footprint.beforeWarmupBytes")
        after = _integer_value(footprint["afterMeasurementBytes"], "$.footprint.afterMeasurementBytes")
        delta = _integer_value(footprint["deltaBytes"], "$.footprint.deltaBytes")
        maximum_observation = (
            18_446_744_073_709_551_615
            if result["platform"]["name"] == "ios"
            else 9_223_372_036_854_775_807
        )
        _require(
            0 <= before <= maximum_observation and 0 <= after <= maximum_observation,
            "$.footprint: observations exceed the platform integer range",
        )
        _require(
            -9_223_372_036_854_775_808 <= delta <= 9_223_372_036_854_775_807,
            "$.footprint.deltaBytes: exceeds the signed 64-bit range",
        )
        difference = after - before
        _require(
            -9_223_372_036_854_775_808 <= difference <= 9_223_372_036_854_775_807,
            "$.footprint: exact difference exceeds the signed 64-bit range",
        )
        _require(delta == difference, "$.footprint.deltaBytes: does not match exact footprint difference")


def validate_semantics(result, expected_profile, expected_fixture_sha, expected_abi):
    _validate_provenance(result, expected_profile, expected_fixture_sha, expected_abi)
    _validate_configuration(result)
    _validate_display_cardinality(result)
    _validate_derived_cadence(result)
    _validate_sample_cardinality(result)
    _validate_draw_quarters(result)
    _validate_summaries(result)
    _validate_invariant_nullability(result)
    _validate_derived_invariants(result)
    _validate_overflow_stage(result)
    _validate_status(result)
    _validate_failure_stage(result)
    _validate_baseline_eligibility(result)
    _validate_footprint(result)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Validate a Kumi native profile result")
    parser.add_argument("result", type=pathlib.Path)
    parser.add_argument("--profile", required=True, choices=("scroll", "accessibility"))
    parser.add_argument("--fixture-sha-file", required=True, type=pathlib.Path)
    parser.add_argument("--abi", required=True, type=int)
    parser.add_argument(
        "--schema",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parents[1]
        / "examples"
        / "native"
        / "profile"
        / "schema"
        / "native-profile-v1.schema.json",
    )
    args = parser.parse_args(argv)

    try:
        result = load_json(args.result)
        schema = load_json(args.schema)
        expected_sha = args.fixture_sha_file.read_text(encoding="ascii").strip()
        if re.fullmatch(r"[0-9a-f]{64}", expected_sha) is None:
            raise ValidationError("fixture SHA file must contain one lowercase SHA-256 digest")
        validate_schema(result, schema)
        validate_semantics(result, args.profile, expected_sha, args.abi)
    except (OSError, ValueError, OverflowError, json.JSONDecodeError) as error:
        print(f"native profile validation failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
