package dev.pine.sample

import kotlin.math.ceil
import org.json.JSONArray
import org.json.JSONObject

internal object PineNativeProfileSemanticValidator {
    private const val LONG_LOWER_BOUND_AS_DOUBLE = -9_223_372_036_854_776_000.0
    private const val LONG_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE = 9_223_372_036_854_776_000.0
    private const val CANONICAL_FIXTURE_NAME = "long-xhtml-horizontal"
    private const val CANONICAL_FIXTURE_REPETITIONS = 64L
    private const val CANONICAL_FIXTURE_SHA256 =
        "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4"
    private const val PROFILE_ABI_VERSION = 11L
    private val runIdPattern = Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
    private val revisionPattern = Regex("^[0-9a-f]{40}$")
    private val sha256Pattern = Regex("^[0-9a-f]{64}$")
    private val commonInvariantNames = listOf(
        "noCoreRelayoutDuringMeasurement",
        "noHostShapingDuringMeasurement",
        "noVisibleBufferGrowthAfterWarmup",
        "displayAndDrawSamplesPresent",
        "drawPresentInEveryQuarter",
        "drawToCallbackRatioAtLeastHalf",
        "scrollDistancePositive",
    )
    private val scrollInvariantNames = listOf("noAccessibilityExtractionInScrollProfile")
    private val accessibilityInvariantNames = listOf(
        "accessibilityPairsPresentInEveryQuarter",
        "firstQueriesExtractOneNonEmptyTree",
        "cachedQueriesReuseExtraction",
    )
    private val counterNames = listOf(
        "coreRelayoutAttemptDelta",
        "hostShaperInvocationDelta",
        "visibleBufferResizeDelta",
        "verticalLayoutBuildDelta",
        "imageDrawCount",
    )
    private val eligibilityInputNames = listOf(
        "physicalDevice",
        "lowPowerModeDisabled",
        "cleanGitTree",
        "displayModeStable",
        "requestedOrScheduledCadenceAtLeast115Hz",
    )

    fun validate(root: JSONObject) {
        validateSchemaValues(root)
        validateProvenance(root)
        validateConfiguration(root)
        validatePlatformSpecificDisplay(root)
        validateFootprint(root)
        validateDisplayCardinality(root)
        validateDerivedCadence(root)
        validateSampleCardinality(root)
        validateDrawQuarters(root)
        validateSummaries(root)
        validateInvariantNullability(root)
        validateReportedInvariants(root)
        validateOverflowStage(root)
        validateStatusAndFailureStage(root)
        validateBaselineEligibility(root)
    }

    private fun validateSchemaValues(root: JSONObject) {
        require(root.requireLong("schemaVersion", minimum = 1) == 1L)
        root.requireString("runId")
        require(root.requireString("status") in setOf("passed", "failed"))
        val profile = root.nullableSchemaString("profile")
        require(profile == null || profile in setOf("scroll", "accessibility"))
        if (!root.isNull("error")) {
            val error = root.getJSONObject("error")
            error.requireExactKeys(setOf("stage", "message"), "$.error")
            require(error.requireString("stage") in PineNativeProfileFailureStage.entries.map { it.wireValue })
            require(error.requireString("message").isNotEmpty())
        }

        root.getJSONObject("platform").apply {
            require(requireString("name") in setOf("ios", "android"))
            requireString("osVersion")
            requireString("deviceModel")
            requireBoolean("isSimulatorOrEmulator")
        }
        root.getJSONObject("fixture").apply {
            nullableSchemaString("name")
            nullableSchemaLong("repetitions", minimum = 1)
            nullableSchemaString("utf8Sha256")?.let { require(sha256Pattern.matches(it)) }
        }
        root.getJSONObject("build").apply {
            requireString("gitRevision")
            require(requireString("gitTreeState") in setOf("clean", "dirty"))
            requireString("appVersion")
            requireString("buildConfiguration")
            requireLong("ffiAbiVersion", minimum = 0)
            requireLong("profileHarnessVersion", minimum = 0)
        }
        root.getJSONObject("configuration").apply {
            nullableSchemaLong("warmupDurationNs", minimum = 1)
            nullableSchemaLong("measureDurationNs", minimum = 1)
            nullableSchemaDouble("scrollSpeedLogicalPxPerSecond", minimum = 0.0)
            nullableSchemaLong("accessibilityCadenceNs", minimum = 1)
            nullableSchemaLong("sampleCapacity", minimum = 1)
        }
        root.getJSONObject("environment").apply {
            nullableSchemaString("thermalState")
            nullableSchemaBoolean("lowPowerMode")
            nullableSchemaString("powerSource")
        }
        root.getJSONObject("display").apply {
            nullableSchemaDouble("maximumRefreshRateHz", minimum = 0.0)
            nullableSchemaDouble("activeDisplayModeRefreshRateHz", minimum = 0.0)
            nullableSchemaDouble("observedEffectiveRefreshRateHz", minimum = 0.0)
            getJSONObject("requestedFrameRateRangeHz").apply {
                requireExactKeys(setOf("min", "max", "preferred"), "$.display.requestedFrameRateRangeHz")
                nullableSchemaDouble("min", minimum = 0.0)
                nullableSchemaDouble("max", minimum = 0.0)
                nullableSchemaDouble("preferred", minimum = 0.0)
            }
            nullableSchemaString("cadenceSource")?.let {
                require(it in setOf("target_timestamp", "display_mode"))
            }
            nullableSchemaLong("nominalPeriodNs", minimum = 0)
            requireLongArray("callbackStartOffsetNs", minimum = 0)
            requireLongArray("callbackIntervalNs", minimum = 0)
            requireLongArray("scheduledPeriodNs", minimum = 0)
            requireLongArray("displayModeId", minimum = 0)
            requireDoubleArray("displayModeRefreshRateHz", minimum = 0.0)
            nullableSchemaLong("displayModeChangeCount", minimum = 0)
            nullableSchemaLong("sampleOverflowCount", minimum = 0)
            validateSummarySchema("summaryMs")
            nullableSchemaLong("estimatedMissedPeriods", minimum = 0)
            nullableSchemaString("missedEstimateUnavailableReason")?.let {
                require(it in setOf("cadence_mismatch", "mode_changed"))
            }
        }
        root.getJSONObject("scroll").apply {
            for (key in listOf(
                "viewportWidthLogicalPx", "viewportHeightLogicalPx", "contentHeightLogicalPx",
                "startOffsetLogicalPx", "endOffsetLogicalPx", "absoluteDistanceLogicalPx",
            )) nullableSchemaDouble(key, minimum = 0.0)
            requireLongArray("drawStartOffsetNs", minimum = 0)
            requireLongArray("drawDurationNs", minimum = 0)
            nullableSchemaLong("drawSampleOverflowCount", minimum = 0)
            validateSummarySchema("drawSummaryMs")
            requireLongArray("visibleLookupStartOffsetNs", minimum = 0)
            requireLongArray("visibleLookupDurationNs", minimum = 0)
            nullableSchemaLong("visibleLookupSampleOverflowCount", minimum = 0)
            validateSummarySchema("visibleLookupSummaryMs")
            requireLongArray("drawCountByQuarter", minimum = 0)
        }
        root.getJSONObject("accessibility").apply {
            nullableSchemaLong("queryPairCount", minimum = 0)
            for (key in listOf(
                "queryPairStartOffsetNs", "firstQueryDurationNs", "cachedQueryDurationNs", "itemCount",
                "firstQueryExtractionDelta", "cachedQueryExtractionDelta",
            )) requireLongArray(key, minimum = 0)
            nullableSchemaLong("sampleOverflowCount", minimum = 0)
            validateSummarySchema("firstQuerySummaryMs")
            validateSummarySchema("cachedQuerySummaryMs")
            nullableSchemaLong("extractionAttemptDelta", minimum = 0)
        }
        root.getJSONObject("footprint").apply {
            require(requireString("metric") in setOf("phys_footprint", "pss", "unavailable"))
            nullableSchemaLong("beforeWarmupBytes", minimum = 0)
            nullableSchemaLong("afterMeasurementBytes", minimum = 0)
            nullableSchemaLong("deltaBytes")
        }
        root.getJSONObject("counters").apply {
            for (key in counterNames) nullableSchemaLong(key, minimum = 0)
        }
        root.getJSONObject("invariants").apply {
            for (key in commonInvariantNames + scrollInvariantNames + accessibilityInvariantNames) {
                nullableSchemaBoolean(key)
            }
        }
        root.getJSONObject("baselineEligibility").apply {
            for (key in eligibilityInputNames + "eligibleFor120HzBaseline") nullableSchemaBoolean(key)
        }
        root.getJSONArray("measurementNotes").requireStrings("$.measurementNotes")
    }

    private fun validateProvenance(root: JSONObject) {
        require(runIdPattern.matches(root.getString("runId"))) { "runId must be a canonical UUID" }
        val platform = root.getJSONObject("platform")
        require(platform.getString("osVersion").isNotEmpty())
        require(platform.getString("deviceModel").isNotEmpty())
        val build = root.getJSONObject("build")
        require(revisionPattern.matches(build.getString("gitRevision")))
        require(build.getString("appVersion").isNotEmpty())
        require(build.getString("buildConfiguration").isNotEmpty())
        require(build.getLong("ffiAbiVersion") == PROFILE_ABI_VERSION)
        require(build.getLong("profileHarnessVersion") == 1L)

        val fixture = root.getJSONObject("fixture")
        fixture.nullableString("name")?.let { require(it == CANONICAL_FIXTURE_NAME) }
        fixture.nullableLong("repetitions")?.let { require(it == CANONICAL_FIXTURE_REPETITIONS) }
        fixture.nullableString("utf8Sha256")?.let { require(it == CANONICAL_FIXTURE_SHA256) }
        root.getJSONObject("environment").apply {
            nullableString("thermalState")?.let {
                require(it in setOf("nominal", "fair", "serious", "critical", "unknown"))
            }
            nullableString("powerSource")?.let {
                require(it in setOf("battery", "external", "unknown"))
            }
        }
    }

    private fun validateConfiguration(root: JSONObject) {
        if (root.errorStage() == PineNativeProfileFailureStage.LAUNCH_CONFIGURATION) return
        val profile = requireNotNull(root.nullableString("profile"))
        val fixture = root.getJSONObject("fixture")
        require(fixture.allNonNull(listOf("name", "repetitions", "utf8Sha256")))
        val configuration = root.getJSONObject("configuration")
        require(configuration.allNonNull(listOf(
            "warmupDurationNs", "measureDurationNs", "scrollSpeedLogicalPxPerSecond",
            "accessibilityCadenceNs", "sampleCapacity",
        )))
        val validated = PineNativeProfileConfiguration.validated(
            profile = PineNativeProfileKind.entries.first { it.wireValue == profile },
            warmupDurationNs = configuration.getLong("warmupDurationNs"),
            measureDurationNs = configuration.getLong("measureDurationNs"),
            scrollSpeedLogicalPxPerSecond = configuration.getDouble("scrollSpeedLogicalPxPerSecond"),
            accessibilityCadenceNs = configuration.getLong("accessibilityCadenceNs"),
        )
        require(configuration.getLong("sampleCapacity") == validated.sampleCapacity.toLong())
    }

    private fun validatePlatformSpecificDisplay(root: JSONObject) {
        val platform = root.getJSONObject("platform").getString("name")
        val display = root.getJSONObject("display")
        if (platform == "ios") {
            require(display.isNull("activeDisplayModeRefreshRateHz"))
            display.nullableString("cadenceSource")?.let { require(it == "target_timestamp") }
            require(display.isNull("missedEstimateUnavailableReason"))
        } else {
            display.nullableString("cadenceSource")?.let { require(it == "display_mode") }
        }
    }

    private fun validateFootprint(root: JSONObject) {
        val footprint = root.getJSONObject("footprint")
        val before = footprint.nullableLong("beforeWarmupBytes")
        val after = footprint.nullableLong("afterMeasurementBytes")
        val delta = footprint.nullableLong("deltaBytes")
        if (footprint.getString("metric") == "unavailable") {
            require(before == null && after == null && delta == null)
            return
        }
        require(footprint.getString("metric") == if (root.platformName() == "ios") "phys_footprint" else "pss")
        require(before != null && after != null && before >= 0 && after >= 0)
        require(delta == Math.subtractExact(after, before))
    }

    private fun validateDisplayCardinality(root: JSONObject) {
        val display = root.getJSONObject("display")
        val callbackCount = display.getJSONArray("callbackStartOffsetNs").length()
        require(display.getJSONArray("callbackIntervalNs").length() == (callbackCount - 1).coerceAtLeast(0))
        if (root.platformName() == "ios") {
            require(display.getJSONArray("scheduledPeriodNs").length() == callbackCount)
            require(display.getJSONArray("displayModeId").length() == 0)
            require(display.getJSONArray("displayModeRefreshRateHz").length() == 0)
        } else {
            require(display.getJSONArray("scheduledPeriodNs").length() == 0)
            require(display.getJSONArray("displayModeId").length() == callbackCount)
            require(display.getJSONArray("displayModeRefreshRateHz").length() == callbackCount)
        }
    }

    private fun validateDerivedCadence(root: JSONObject) {
        val display = root.getJSONObject("display")
        val callbackStarts = display.longList("callbackStartOffsetNs")
        val intervals = display.longList("callbackIntervalNs")
        val expected: PineNativeProfileCadenceEstimate
        if (root.platformName() == "ios") {
            val scheduled = display.longList("scheduledPeriodNs")
            require(scheduled.all { it > 0 })
            if (scheduled.isEmpty()) {
                expected = PineNativeProfileCadenceEstimate(null, null, null, null)
            } else {
                val nominal = nearestRank(scheduled.sorted(), 50)
                val missed = if (intervals.isEmpty()) null else intervals.indices.fold(0L) { total, index ->
                    Math.addExact(total, PineNativeProfileStatistics.missedPeriods(intervals[index], scheduled[index]))
                }
                expected = PineNativeProfileCadenceEstimate(nominal, null, missed, null)
            }
        } else if (callbackStarts.isEmpty()) {
            expected = PineNativeProfileCadenceEstimate(null, null, null, null)
        } else {
            val activeRate = requireNotNull(display.nullableDouble("activeDisplayModeRefreshRateHz"))
            val observedRate = display.nullableDouble("observedEffectiveRefreshRateHz")
            val warmup = observedRate?.let {
                longArrayOf(PineNativeProfileStatistics.roundedPeriodNanoseconds(it))
            } ?: longArrayOf()
            expected = PineNativeProfileStatistics.androidCadence(
                warmupCallbackIntervalNs = warmup,
                measurementCallbackIntervalNs = intervals.toLongArray(),
                displayModeId = display.longList("displayModeId").toLongArray(),
                displayModeRefreshRateHz = display.doubleList("displayModeRefreshRateHz").toDoubleArray(),
                activeDisplayModeRefreshRateHz = activeRate,
            )
        }
        require(display.nullableLong("nominalPeriodNs") == expected.nominalPeriodNs)
        require(display.nullableLong("estimatedMissedPeriods") == expected.estimatedMissedPeriods)
        require(display.nullableString("missedEstimateUnavailableReason") == expected.unavailableReason?.wireValue)
    }

    private fun validateSampleCardinality(root: JSONObject) {
        val scroll = root.getJSONObject("scroll")
        require(scroll.getJSONArray("drawStartOffsetNs").length() == scroll.getJSONArray("drawDurationNs").length())
        require(scroll.getJSONArray("visibleLookupStartOffsetNs").length() == scroll.getJSONArray("visibleLookupDurationNs").length())
        val accessibility = root.getJSONObject("accessibility")
        val count = accessibility.nullableLong("queryPairCount") ?: 0L
        for (key in listOf(
            "queryPairStartOffsetNs", "firstQueryDurationNs", "cachedQueryDurationNs", "itemCount",
            "firstQueryExtractionDelta", "cachedQueryExtractionDelta",
        )) require(accessibility.getJSONArray(key).length().toLong() == count)
    }

    private fun validateDrawQuarters(root: JSONObject) {
        val scroll = root.getJSONObject("scroll")
        val starts = scroll.longList("drawStartOffsetNs")
        val reported = scroll.longList("drawCountByQuarter")
        if (starts.isNotEmpty() || reported.isNotEmpty()) {
            require(reported == deriveQuarterCounts(starts, requireNotNull(root.measureDurationNs())))
        }
    }

    private fun validateSummaries(root: JSONObject) {
        val display = root.getJSONObject("display")
        val scroll = root.getJSONObject("scroll")
        val accessibility = root.getJSONObject("accessibility")
        validateSummary(display, "callbackIntervalNs", "sampleOverflowCount", "summaryMs")
        validateSummary(scroll, "drawDurationNs", "drawSampleOverflowCount", "drawSummaryMs")
        validateSummary(scroll, "visibleLookupDurationNs", "visibleLookupSampleOverflowCount", "visibleLookupSummaryMs")
        validateSummary(accessibility, "firstQueryDurationNs", "sampleOverflowCount", "firstQuerySummaryMs")
        validateSummary(accessibility, "cachedQueryDurationNs", "sampleOverflowCount", "cachedQuerySummaryMs")
    }

    private fun validateSummary(owner: JSONObject, samplesKey: String, overflowKey: String, summaryKey: String) {
        val samples = owner.longList(samplesKey)
        val shouldExist = samples.isNotEmpty() && owner.nullableLong(overflowKey) == 0L
        require((!owner.isNull(summaryKey)) == shouldExist)
        if (shouldExist) {
            val expected = PineNativeProfileStatistics.summaryMilliseconds(samples.toLongArray())
            require(owner.getJSONObject(summaryKey).toSummary() == expected)
        }
    }

    private fun validateInvariantNullability(root: JSONObject) {
        val profile = root.nullableString("profile")
        val invariants = root.getJSONObject("invariants")
        when (profile) {
            null -> require((commonInvariantNames + scrollInvariantNames + accessibilityInvariantNames).all(invariants::isNull))
            "scroll" -> require(accessibilityInvariantNames.all(invariants::isNull))
            "accessibility" -> require(scrollInvariantNames.all(invariants::isNull))
        }
    }

    private fun validateReportedInvariants(root: JSONObject) {
        val invariants = root.getJSONObject("invariants")
        val counters = root.getJSONObject("counters")
        validateReportedBoolean(invariants, "noCoreRelayoutDuringMeasurement", counters.nullableLong("coreRelayoutAttemptDelta")?.let { it == 0L })
        validateReportedBoolean(invariants, "noHostShapingDuringMeasurement", counters.nullableLong("hostShaperInvocationDelta")?.let { it == 0L })
        validateReportedBoolean(invariants, "noVisibleBufferGrowthAfterWarmup", counters.nullableLong("visibleBufferResizeDelta")?.let { it == 0L })
        val display = root.getJSONObject("display")
        val scroll = root.getJSONObject("scroll")
        val accessibility = root.getJSONObject("accessibility")
        val callbackCount = display.getJSONArray("callbackStartOffsetNs").length()
        val drawCount = scroll.getJSONArray("drawDurationNs").length()
        validateReportedBoolean(invariants, "displayAndDrawSamplesPresent", callbackCount > 0 && drawCount > 0)
        val drawQuarters = root.measureDurationNs()?.let { deriveQuarterCounts(scroll.longList("drawStartOffsetNs"), it) }
        validateReportedBoolean(invariants, "drawPresentInEveryQuarter", drawQuarters?.all { it > 0 })
        validateReportedBoolean(invariants, "drawToCallbackRatioAtLeastHalf", callbackCount > 0 && drawCount * 2 >= callbackCount)
        validateReportedBoolean(invariants, "scrollDistancePositive", scroll.nullableDouble("absoluteDistanceLogicalPx")?.let { it > 0 })
        when (root.nullableString("profile")) {
            "scroll" -> validateReportedBoolean(
                invariants,
                "noAccessibilityExtractionInScrollProfile",
                accessibility.nullableLong("extractionAttemptDelta")?.let { it == 0L },
            )
            "accessibility" -> {
                val starts = accessibility.longList("queryPairStartOffsetNs")
                val duration = root.measureDurationNs()
                val coverage = duration?.takeIf { it > 0 }?.let {
                    starts.filter { start -> start < it }.map { start -> (start * 4 / it).toInt() }.toSet() == setOf(0, 1, 2, 3)
                }
                validateReportedBoolean(invariants, "accessibilityPairsPresentInEveryQuarter", coverage)
                val items = accessibility.longList("itemCount")
                val first = accessibility.longList("firstQueryExtractionDelta")
                val cached = accessibility.longList("cachedQueryExtractionDelta")
                validateReportedBoolean(
                    invariants,
                    "firstQueriesExtractOneNonEmptyTree",
                    items.isNotEmpty() && items.zip(first).all { (item, delta) -> item > 0 && delta == 1L },
                )
                validateReportedBoolean(
                    invariants,
                    "cachedQueriesReuseExtraction",
                    cached.isNotEmpty() && cached.all { it == 0L },
                )
            }
        }
    }

    private fun validateOverflowStage(root: JSONObject) {
        val hasOverflow = root.overflowCounts().any { it != null && it > 0 }
        val stage = root.errorStage()
        require(!hasOverflow || stage == PineNativeProfileFailureStage.SAMPLE_OVERFLOW)
        require(stage != PineNativeProfileFailureStage.SAMPLE_OVERFLOW || hasOverflow)
    }

    private fun validateStatusAndFailureStage(root: JSONObject) {
        val status = root.getString("status")
        val stage = root.errorStage()
        require((status == "passed") == (stage == null))
        if (status == "passed") {
            validateCompleteResult(root, "passed result")
            require(root.applicableInvariantNames().all { root.getJSONObject("invariants").getBoolean(it) })
            return
        }
        require(root.getJSONObject("error").getString("message").isNotEmpty())
        when (stage) {
            PineNativeProfileFailureStage.LAUNCH_CONFIGURATION,
            PineNativeProfileFailureStage.LAYOUT,
            PineNativeProfileFailureStage.LIFECYCLE_INTERRUPTED -> Unit
            PineNativeProfileFailureStage.SAMPLE_OVERFLOW -> {
                // Warm-up cadence belongs to display samples but is not exported as measurement data.
                val hasOwnedSamples = root.hasRawSamples() ||
                    root.getJSONObject("display").getLong("sampleOverflowCount") > 0
                require(root.hasCompleteGeometry() && hasOwnedSamples)
            }
            PineNativeProfileFailureStage.DRAW,
            PineNativeProfileFailureStage.ACCESSIBILITY_QUERY -> require(
                root.hasCompleteGeometry() && root.hasRawSamples() && root.hasCompleteCounters()
                    && !root.getJSONObject("accessibility").isNull("extractionAttemptDelta"),
            )
            PineNativeProfileFailureStage.WORKLOAD_INTEGRITY -> {
                validateCompleteResult(root, "workload_integrity")
                val invariants = root.getJSONObject("invariants")
                val falseNames = root.applicableInvariantNames().filter { !invariants.getBoolean(it) }.toSet()
                val allNames = (commonInvariantNames + scrollInvariantNames + accessibilityInvariantNames).toSet()
                val mentioned = Regex("[A-Za-z][A-Za-z0-9]*").findAll(root.getJSONObject("error").getString("message"))
                    .map { it.value }.filter { it in allNames }.toSet()
                require(falseNames.isNotEmpty() && mentioned == falseNames)
            }
            PineNativeProfileFailureStage.JSON_ENCODE,
            PineNativeProfileFailureStage.OUTPUT_WRITE -> validateCompleteResult(root, stage.wireValue)
            null -> error("failed result requires a failure stage")
        }
    }

    private fun validateBaselineEligibility(root: JSONObject) {
        val eligibility = root.getJSONObject("baselineEligibility")
        val stable = root.derivedDisplayModeStable()
        val expected = mapOf(
            "physicalDevice" to !root.getJSONObject("platform").getBoolean("isSimulatorOrEmulator"),
            "lowPowerModeDisabled" to root.getJSONObject("environment").nullableBoolean("lowPowerMode")?.not(),
            "cleanGitTree" to (root.getJSONObject("build").getString("gitTreeState") == "clean"),
            "displayModeStable" to stable,
            "requestedOrScheduledCadenceAtLeast115Hz" to root.derivedCadenceEligibility(stable),
        )
        for ((name, value) in expected) validateReportedBoolean(eligibility, name, value)
        val inputs = eligibilityInputNames.map { eligibility.nullableBoolean(it) }
        val conjunction = if (inputs.any { it == null }) null else inputs.all { it == true }
        require(eligibility.nullableBoolean("eligibleFor120HzBaseline") == conjunction)
        if (root.getJSONObject("build").getString("gitTreeState") == "dirty") {
            require(eligibility.nullableBoolean("eligibleFor120HzBaseline") != true)
        }
        if (root.getString("status") == "passed") {
            require((eligibilityInputNames + "eligibleFor120HzBaseline").all { !eligibility.isNull(it) })
        }
    }

    private fun validateCompleteResult(root: JSONObject, stage: String) {
        val display = root.getJSONObject("display")
        val accessibility = root.getJSONObject("accessibility")
        val environment = root.getJSONObject("environment")
        val eligibility = root.getJSONObject("baselineEligibility")
        require(root.hasCompleteGeometry()) { "$stage requires complete geometry" }
        require(root.getJSONObject("scroll").getJSONArray("drawCountByQuarter").length() == 4)
        require(environment.allNonNull(listOf("thermalState", "lowPowerMode", "powerSource")))
        require(root.hasCompleteCounters())
        require(root.overflowCounts().all { it == 0L })
        require(!accessibility.isNull("queryPairCount") && !accessibility.isNull("extractionAttemptDelta"))
        require(root.applicableInvariantNames().all { !root.getJSONObject("invariants").isNull(it) })
        require((eligibilityInputNames + "eligibleFor120HzBaseline").all { !eligibility.isNull(it) })
        require(display.allNonNull(listOf(
            "maximumRefreshRateHz", "observedEffectiveRefreshRateHz", "cadenceSource",
            "displayModeChangeCount", "sampleOverflowCount",
        )))
        if (root.platformName() == "ios") {
            require(display.getString("cadenceSource") == "target_timestamp")
            require(display.getJSONArray("callbackStartOffsetNs").length() == 0 || !display.isNull("nominalPeriodNs"))
            require(!display.isNull("estimatedMissedPeriods"))
            require(display.isNull("missedEstimateUnavailableReason"))
        } else {
            require(display.getString("cadenceSource") == "display_mode")
            require(!display.isNull("activeDisplayModeRefreshRateHz"))
            if (display.getJSONArray("callbackStartOffsetNs").length() > 0 && display.getLong("displayModeChangeCount") == 0L) {
                require(!display.isNull("nominalPeriodNs"))
            }
            if (display.getLong("displayModeChangeCount") > 0) {
                require(display.isNull("estimatedMissedPeriods"))
                require(display.getString("missedEstimateUnavailableReason") == "mode_changed")
            } else {
                val available = !display.isNull("estimatedMissedPeriods") && display.isNull("missedEstimateUnavailableReason")
                val mismatch = display.isNull("estimatedMissedPeriods")
                    && display.nullableString("missedEstimateUnavailableReason") == "cadence_mismatch"
                require(available || mismatch)
            }
        }
    }

    private fun validateReportedBoolean(owner: JSONObject, key: String, expected: Boolean?) {
        owner.nullableBoolean(key)?.let { require(expected != null && it == expected) { "$key contradicts raw data" } }
    }

    private fun JSONObject.derivedDisplayModeStable(): Boolean? {
        val display = getJSONObject("display")
        val changes = display.nullableLong("displayModeChangeCount") ?: return null
        if (platformName() == "ios") return changes == 0L
        val active = display.nullableDouble("activeDisplayModeRefreshRateHz") ?: return null
        val ids = display.longList("displayModeId")
        val rates = display.doubleList("displayModeRefreshRateHz")
        if (ids.isEmpty() || rates.isEmpty()) return false
        return changes == 0L && ids.all { it == ids.first() } && rates.all { it == rates.first() } && rates.first() == active
    }

    private fun JSONObject.derivedCadenceEligibility(stable: Boolean?): Boolean? {
        val display = getJSONObject("display")
        if (display.isNull("cadenceSource")) return null
        if (platformName() == "ios") {
            val periods = display.longList("scheduledPeriodNs")
            if (periods.isEmpty()) return false
            return periods.count { it > 0 && it <= 1_000_000_000L / 115L } * 100 >= periods.size * 95
        }
        val active = display.nullableDouble("activeDisplayModeRefreshRateHz") ?: return null
        stable ?: return null
        val preferred = display.getJSONObject("requestedFrameRateRangeHz").nullableDouble("preferred")
        return stable && active >= 115.0 && (preferred == null || preferred >= 115.0)
    }

    private fun JSONObject.hasCompleteGeometry(): Boolean = getJSONObject("scroll").allNonNull(listOf(
        "viewportWidthLogicalPx", "viewportHeightLogicalPx", "contentHeightLogicalPx",
        "startOffsetLogicalPx", "endOffsetLogicalPx", "absoluteDistanceLogicalPx",
    ))

    private fun JSONObject.hasRawSamples(): Boolean {
        val display = getJSONObject("display")
        val scroll = getJSONObject("scroll")
        val accessibility = getJSONObject("accessibility")
        return listOf("callbackStartOffsetNs", "callbackIntervalNs", "scheduledPeriodNs", "displayModeId")
            .any { display.getJSONArray(it).length() > 0 }
            || listOf("drawStartOffsetNs", "drawDurationNs", "visibleLookupStartOffsetNs", "visibleLookupDurationNs")
                .any { scroll.getJSONArray(it).length() > 0 }
            || accessibility.getJSONArray("queryPairStartOffsetNs").length() > 0
    }

    private fun JSONObject.hasCompleteCounters(): Boolean = getJSONObject("counters").allNonNull(counterNames)

    private fun JSONObject.applicableInvariantNames(): List<String> = commonInvariantNames + when (nullableString("profile")) {
        "scroll" -> scrollInvariantNames
        "accessibility" -> accessibilityInvariantNames
        else -> emptyList()
    }

    private fun JSONObject.overflowCounts(): List<Long?> = listOf(
        getJSONObject("display").nullableLong("sampleOverflowCount"),
        getJSONObject("scroll").nullableLong("drawSampleOverflowCount"),
        getJSONObject("scroll").nullableLong("visibleLookupSampleOverflowCount"),
        getJSONObject("accessibility").nullableLong("sampleOverflowCount"),
    )

    private fun JSONObject.errorStage(): PineNativeProfileFailureStage? = if (isNull("error")) {
        null
    } else {
        val value = getJSONObject("error").getString("stage")
        PineNativeProfileFailureStage.entries.first { it.wireValue == value }
    }

    private fun JSONObject.platformName(): String = getJSONObject("platform").getString("name")
    private fun JSONObject.measureDurationNs(): Long? = getJSONObject("configuration").nullableLong("measureDurationNs")

    private fun deriveQuarterCounts(starts: List<Long>, duration: Long): List<Long> {
        require(duration > 0)
        val counts = MutableList(4) { 0L }
        for (start in starts) {
            require(start in 0 until duration)
            counts[(start * 4 / duration).toInt()] += 1L
        }
        return counts
    }

    private fun nearestRank(sorted: List<Long>, percentile: Int): Long {
        require(sorted.isNotEmpty())
        val rank = ceil(percentile / 100.0 * sorted.size).toInt().coerceAtLeast(1)
        return sorted[rank - 1]
    }

    private fun JSONObject.validateSummarySchema(key: String) {
        if (isNull(key)) return
        getJSONObject(key).apply {
            requireExactKeys(setOf("p50", "p95", "p99", "max"), key)
            for (field in listOf("p50", "p95", "p99", "max")) requireDouble(field, minimum = 0.0)
        }
    }

    private fun JSONObject.requireExactKeys(expected: Set<String>, path: String) {
        val actual = keys().asSequence().toSet()
        require(actual == expected) { "$path keys differ" }
    }

    private fun JSONObject.requireString(key: String): String = get(key).also {
        require(it is String) { "$key must be a string" }
    } as String

    private fun JSONObject.requireBoolean(key: String): Boolean = get(key).also {
        require(it is Boolean) { "$key must be a boolean" }
    } as Boolean

    private fun JSONObject.nullableSchemaString(key: String): String? =
        if (isNull(key)) null else requireString(key)

    private fun JSONObject.nullableSchemaBoolean(key: String): Boolean? =
        if (isNull(key)) null else requireBoolean(key)

    private fun JSONObject.requireLong(key: String, minimum: Long? = null): Long =
        exactLong(get(key), key).also { if (minimum != null) require(it >= minimum) }

    private fun JSONObject.nullableSchemaLong(key: String, minimum: Long? = null): Long? =
        if (isNull(key)) null else requireLong(key, minimum)

    private fun JSONObject.requireDouble(key: String, minimum: Double? = null): Double =
        finiteDouble(get(key), key).also { if (minimum != null) require(it >= minimum) }

    private fun JSONObject.nullableSchemaDouble(key: String, minimum: Double? = null): Double? =
        if (isNull(key)) null else requireDouble(key, minimum)

    private fun JSONObject.requireLongArray(key: String, minimum: Long) {
        val array = getJSONArray(key)
        repeat(array.length()) { exactLong(array.get(it), "$key[$it]").also { value -> require(value >= minimum) } }
    }

    private fun JSONObject.requireDoubleArray(key: String, minimum: Double) {
        val array = getJSONArray(key)
        repeat(array.length()) { finiteDouble(array.get(it), "$key[$it]").also { value -> require(value >= minimum) } }
    }

    private fun JSONArray.requireStrings(path: String) {
        repeat(length()) { require(get(it) is String) { "$path[$it] must be a string" } }
    }

    internal fun exactLong(value: Any, path: String): Long {
        require(value is Number) { "$path must be an integer" }
        if (value is Double || value is Float) {
            val double = value.toDouble()
            require(
                double.isFinite() &&
                    double >= LONG_LOWER_BOUND_AS_DOUBLE &&
                    double < LONG_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE &&
                    double == kotlin.math.floor(double),
            ) { "$path must be an integer in the signed Long range" }
            return double.toLong()
        }
        return value.toString().toLongOrNull()
            ?: throw IllegalArgumentException("$path must be an integer in the signed Long range")
    }

    private fun finiteDouble(value: Any, path: String): Double {
        require(value is Number) { "$path must be a number" }
        return value.toDouble().also { require(it.isFinite()) { "$path must be finite" } }
    }

    private fun JSONObject.allNonNull(keys: Collection<String>): Boolean = keys.all { !isNull(it) }
    private fun JSONObject.nullableString(key: String): String? = if (isNull(key)) null else getString(key)
    private fun JSONObject.nullableLong(key: String): Long? = if (isNull(key)) null else getLong(key)
    private fun JSONObject.nullableDouble(key: String): Double? = if (isNull(key)) null else getDouble(key)
    private fun JSONObject.nullableBoolean(key: String): Boolean? = if (isNull(key)) null else getBoolean(key)
    private fun JSONObject.longList(key: String): List<Long> = getJSONArray(key).let { array ->
        List(array.length()) { array.getLong(it) }
    }
    private fun JSONObject.doubleList(key: String): List<Double> = getJSONArray(key).let { array ->
        List(array.length()) { array.getDouble(it) }
    }
    private fun JSONObject.toSummary(): PineNativeProfileSummaryMs = PineNativeProfileSummaryMs(
        getDouble("p50"), getDouble("p95"), getDouble("p99"), getDouble("max"),
    )
}
