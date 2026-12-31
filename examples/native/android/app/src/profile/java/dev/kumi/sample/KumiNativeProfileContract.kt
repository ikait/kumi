package dev.kumi.sample

import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import org.json.JSONArray
import org.json.JSONObject

enum class KumiNativeProfileStatus(val wireValue: String) {
    PASSED("passed"),
    FAILED("failed"),
}

enum class KumiNativeProfilePlatformName(val wireValue: String) {
    IOS("ios"),
    ANDROID("android"),
}

enum class KumiNativeProfileKind(val wireValue: String) {
    SCROLL("scroll"),
    ACCESSIBILITY("accessibility"),
}

enum class KumiNativeProfileMissedEstimateUnavailableReason(val wireValue: String) {
    CADENCE_MISMATCH("cadence_mismatch"),
    MODE_CHANGED("mode_changed"),
}

enum class KumiNativeProfileFailureMinimumData {
    PLATFORM,
    BUILD,
    PROFILE,
    FIXTURE,
    CONFIGURATION,
    GEOMETRY,
    PARTIAL_SAMPLES,
    OVERFLOW_COUNT,
    COUNTERS,
    OBSERVED_DATA,
    COMPLETE_SAMPLES,
    SUMMARIES,
    INVARIANTS,
    COMPLETE_RESULT,
    ENCODED_RESULT,
}

private val kumiNativeParsedFailureMinimum = setOf(
    KumiNativeProfileFailureMinimumData.PLATFORM,
    KumiNativeProfileFailureMinimumData.BUILD,
    KumiNativeProfileFailureMinimumData.PROFILE,
    KumiNativeProfileFailureMinimumData.FIXTURE,
    KumiNativeProfileFailureMinimumData.CONFIGURATION,
)

enum class KumiNativeProfileFailureStage(
    val wireValue: String,
    val minimumData: Set<KumiNativeProfileFailureMinimumData>,
) {
    LAUNCH_CONFIGURATION(
        "launch_configuration",
        setOf(KumiNativeProfileFailureMinimumData.PLATFORM, KumiNativeProfileFailureMinimumData.BUILD),
    ),
    LAYOUT("layout", kumiNativeParsedFailureMinimum),
    SAMPLE_OVERFLOW(
        "sample_overflow",
        kumiNativeParsedFailureMinimum + setOf(
            KumiNativeProfileFailureMinimumData.GEOMETRY,
            KumiNativeProfileFailureMinimumData.PARTIAL_SAMPLES,
            KumiNativeProfileFailureMinimumData.OVERFLOW_COUNT,
        ),
    ),
    DRAW(
        "draw",
        kumiNativeParsedFailureMinimum + setOf(
            KumiNativeProfileFailureMinimumData.GEOMETRY,
            KumiNativeProfileFailureMinimumData.PARTIAL_SAMPLES,
            KumiNativeProfileFailureMinimumData.COUNTERS,
        ),
    ),
    ACCESSIBILITY_QUERY(
        "accessibility_query",
        kumiNativeParsedFailureMinimum + setOf(
            KumiNativeProfileFailureMinimumData.GEOMETRY,
            KumiNativeProfileFailureMinimumData.PARTIAL_SAMPLES,
            KumiNativeProfileFailureMinimumData.COUNTERS,
        ),
    ),
    LIFECYCLE_INTERRUPTED(
        "lifecycle_interrupted",
        setOf(KumiNativeProfileFailureMinimumData.OBSERVED_DATA),
    ),
    WORKLOAD_INTEGRITY(
        "workload_integrity",
        setOf(
            KumiNativeProfileFailureMinimumData.COMPLETE_SAMPLES,
            KumiNativeProfileFailureMinimumData.SUMMARIES,
            KumiNativeProfileFailureMinimumData.COUNTERS,
            KumiNativeProfileFailureMinimumData.INVARIANTS,
        ),
    ),
    JSON_ENCODE("json_encode", setOf(KumiNativeProfileFailureMinimumData.COMPLETE_RESULT)),
    OUTPUT_WRITE("output_write", setOf(KumiNativeProfileFailureMinimumData.ENCODED_RESULT)),
    ;
}

data class KumiNativeProfileSummaryMs(
    val p50: Double,
    val p95: Double,
    val p99: Double,
    val max: Double,
)

data class KumiNativeProfileCadenceEstimate(
    val nominalPeriodNs: Long?,
    val observedEffectiveRefreshRateHz: Double?,
    val estimatedMissedPeriods: Long?,
    val unavailableReason: KumiNativeProfileMissedEstimateUnavailableReason?,
)

object KumiNativeProfileStatistics {
    private const val UINT64_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE = 18_446_744_073_709_551_616.0
    private const val LONG_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE = 9_223_372_036_854_775_808.0

    fun summaryMilliseconds(samples: LongArray): KumiNativeProfileSummaryMs? {
        if (samples.isEmpty()) return null
        require(samples.all { it >= 0 }) { "summary samples must be non-negative" }
        val sorted = samples.sortedArray()
        return KumiNativeProfileSummaryMs(
            p50 = nearestRank(sorted, 50) / 1_000_000.0,
            p95 = nearestRank(sorted, 95) / 1_000_000.0,
            p99 = nearestRank(sorted, 99) / 1_000_000.0,
            max = sorted.last() / 1_000_000.0,
        )
    }

    fun missedPeriods(intervalNs: Long, expectedPeriodNs: Long): Long {
        require(intervalNs >= 0) { "interval must be non-negative" }
        require(expectedPeriodNs > 0) { "expected period must be positive" }
        val quotient = intervalNs / expectedPeriodNs
        val remainder = intervalNs % expectedPeriodNs
        val halfRoundedUp = expectedPeriodNs / 2 + expectedPeriodNs % 2
        val roundedPeriods = Math.addExact(quotient, if (remainder >= halfRoundedUp) 1 else 0)
        return (roundedPeriods - 1).coerceAtLeast(0)
    }

    fun androidCadence(
        warmupCallbackIntervalNs: LongArray,
        measurementCallbackIntervalNs: LongArray,
        displayModeId: LongArray,
        displayModeRefreshRateHz: DoubleArray,
        activeDisplayModeRefreshRateHz: Double,
    ): KumiNativeProfileCadenceEstimate {
        require(activeDisplayModeRefreshRateHz.isFinite() && activeDisplayModeRefreshRateHz > 0)
        require(displayModeId.size == displayModeRefreshRateHz.size)
        require(displayModeId.size == measurementCallbackIntervalNs.size + 1)
        require(displayModeRefreshRateHz.all { it.isFinite() && it > 0 })
        require(warmupCallbackIntervalNs.all { it > 0 })
        require(measurementCallbackIntervalNs.all { it >= 0 })

        val warmupMedian = warmupCallbackIntervalNs.takeIf { it.isNotEmpty() }
            ?.sortedArray()
            ?.let { nearestRank(it, 50) }
        val observedRate = warmupMedian?.let { 1_000_000_000.0 / it }
        val nominal = roundedPeriodNanoseconds(activeDisplayModeRefreshRateHz)
        if (displayModeId.distinct().size > 1 || displayModeRefreshRateHz.any {
                it != displayModeRefreshRateHz.first()
            }
            || displayModeRefreshRateHz.firstOrNull()?.let { it != activeDisplayModeRefreshRateHz } == true
        ) {
            return KumiNativeProfileCadenceEstimate(
                null,
                observedRate,
                null,
                KumiNativeProfileMissedEstimateUnavailableReason.MODE_CHANGED,
            )
        }
        if (warmupMedian == null || abs(warmupMedian - nominal).toDouble() / nominal > 0.10) {
            return KumiNativeProfileCadenceEstimate(
                nominal,
                observedRate,
                null,
                KumiNativeProfileMissedEstimateUnavailableReason.CADENCE_MISMATCH,
            )
        }
        val missed = measurementCallbackIntervalNs.fold(0L) { total, interval ->
            Math.addExact(total, missedPeriods(interval, nominal))
        }
        return KumiNativeProfileCadenceEstimate(nominal, observedRate, missed, null)
    }

    private fun nearestRank(sorted: LongArray, percentile: Int): Long {
        require(sorted.isNotEmpty())
        val rank = ceil(percentile / 100.0 * sorted.size).toInt().coerceAtLeast(1)
        return sorted[rank - 1]
    }

    internal fun roundedPeriodNanoseconds(refreshRateHz: Double): Long {
        require(refreshRateHz.isFinite() && refreshRateHz > 0)
        val period = 1_000_000_000.0 / refreshRateHz
        require(
            period.isFinite() && period > 0 &&
                period < UINT64_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE &&
                period < LONG_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE,
        ) { "derived period is outside the supported integer range" }
        val rounded = floor(period + 0.5)
        require(
            rounded.isFinite() && rounded >= 1.0 &&
                rounded < UINT64_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE &&
                rounded < LONG_UPPER_BOUND_EXCLUSIVE_AS_DOUBLE,
        ) { "rounded period is outside the supported integer range" }
        val exact = rounded.toLong()
        require(exact > 0 && exact.toDouble() == rounded) {
            "rounded period is not exactly representable as a positive Long"
        }
        return exact
    }
}

data class KumiNativeProfileConfiguration(
    val profile: KumiNativeProfileKind,
    val warmupDurationNs: Long,
    val measureDurationNs: Long,
    val scrollSpeedLogicalPxPerSecond: Double,
    val accessibilityCadenceNs: Long,
    val sampleCapacity: Int,
) {
    companion object {
        private const val MAX_TOTAL_DURATION_NS = 30_000_000_000L

        fun validated(
            profile: KumiNativeProfileKind,
            warmupDurationNs: Long,
            measureDurationNs: Long,
            scrollSpeedLogicalPxPerSecond: Double,
            accessibilityCadenceNs: Long,
        ): KumiNativeProfileConfiguration {
            require(warmupDurationNs > 0 && measureDurationNs > 0)
            require(scrollSpeedLogicalPxPerSecond.isFinite() && scrollSpeedLogicalPxPerSecond > 0)
            require(accessibilityCadenceNs > 0)
            if (profile == KumiNativeProfileKind.ACCESSIBILITY) {
                require(measureDurationNs >= Math.multiplyExact(accessibilityCadenceNs, 8)) {
                    "accessibility measurement must span at least eight query cadences"
                }
            }
            return KumiNativeProfileConfiguration(
                profile,
                warmupDurationNs,
                measureDurationNs,
                scrollSpeedLogicalPxPerSecond,
                accessibilityCadenceNs,
                sampleCapacity(warmupDurationNs, measureDurationNs),
            )
        }

        fun sampleCapacity(warmupDurationNs: Long, measureDurationNs: Long): Int {
            require(warmupDurationNs > 0 && measureDurationNs > 0)
            val total = Math.addExact(warmupDurationNs, measureDurationNs)
            require(total <= MAX_TOTAL_DURATION_NS) { "profile duration exceeds 30 seconds" }
            val callbacks = Math.addExact(Math.multiplyExact(total, 240), 999_999_999) / 1_000_000_000
            val capacity = Math.addExact(callbacks, 64).toInt()
            require(capacity in 1..8_192) { "sample capacity exceeds 8192" }
            return capacity
        }
    }
}

data class KumiNativeProfilePlatform(
    val name: KumiNativeProfilePlatformName,
    val osVersion: String,
    val deviceModel: String,
    val isSimulatorOrEmulator: Boolean,
)

data class KumiNativeProfileBuild(
    val gitRevision: String,
    val gitTreeState: String,
    val appVersion: String,
    val buildConfiguration: String,
    val ffiAbiVersion: Int,
    val profileHarnessVersion: Int,
)

data class KumiNativeProfileError(
    val stage: KumiNativeProfileFailureStage,
    val message: String,
)

data class KumiNativeProfileFixture(
    val name: String?,
    val repetitions: Int?,
    val utf8Sha256: String?,
)

data class KumiNativeProfileConfigurationObservation(
    val warmupDurationNs: Long?,
    val measureDurationNs: Long?,
    val scrollSpeedLogicalPxPerSecond: Double?,
    val accessibilityCadenceNs: Long?,
    val sampleCapacity: Int?,
)

data class KumiNativeProfileEnvironmentObservation(
    val thermalState: String?,
    val lowPowerMode: Boolean?,
    val powerSource: String?,
)

data class KumiNativeProfileRequestedFrameRateRangeHz(
    val min: Double?,
    val max: Double?,
    val preferred: Double?,
)

data class KumiNativeProfileDisplay(
    val maximumRefreshRateHz: Double?,
    val activeDisplayModeRefreshRateHz: Double?,
    val observedEffectiveRefreshRateHz: Double?,
    val requestedFrameRateRangeHz: KumiNativeProfileRequestedFrameRateRangeHz,
    val cadenceSource: String?,
    val nominalPeriodNs: Long?,
    val callbackStartOffsetNs: List<Long>,
    val callbackIntervalNs: List<Long>,
    val scheduledPeriodNs: List<Long>,
    val displayModeId: List<Long>,
    val displayModeRefreshRateHz: List<Double>,
    val displayModeChangeCount: Long?,
    val sampleOverflowCount: Long?,
    val summaryMs: KumiNativeProfileSummaryMs?,
    val estimatedMissedPeriods: Long?,
    val missedEstimateUnavailableReason: String?,
)

data class KumiNativeProfileScroll(
    val viewportWidthLogicalPx: Double?,
    val viewportHeightLogicalPx: Double?,
    val contentHeightLogicalPx: Double?,
    val startOffsetLogicalPx: Double?,
    val endOffsetLogicalPx: Double?,
    val absoluteDistanceLogicalPx: Double?,
    val drawStartOffsetNs: List<Long>,
    val drawDurationNs: List<Long>,
    val drawSampleOverflowCount: Long?,
    val drawSummaryMs: KumiNativeProfileSummaryMs?,
    val visibleLookupStartOffsetNs: List<Long>,
    val visibleLookupDurationNs: List<Long>,
    val visibleLookupSampleOverflowCount: Long?,
    val visibleLookupSummaryMs: KumiNativeProfileSummaryMs?,
    val drawCountByQuarter: List<Long>,
)

data class KumiNativeProfileAccessibility(
    val queryPairCount: Int?,
    val queryPairStartOffsetNs: List<Long>,
    val firstQueryDurationNs: List<Long>,
    val cachedQueryDurationNs: List<Long>,
    val itemCount: List<Long>,
    val firstQueryExtractionDelta: List<Long>,
    val cachedQueryExtractionDelta: List<Long>,
    val sampleOverflowCount: Long?,
    val firstQuerySummaryMs: KumiNativeProfileSummaryMs?,
    val cachedQuerySummaryMs: KumiNativeProfileSummaryMs?,
    val extractionAttemptDelta: Long?,
)

data class KumiNativeProfileCounters(
    val coreRelayoutAttemptDelta: Long?,
    val hostShaperInvocationDelta: Long?,
    val visibleBufferResizeDelta: Long?,
    val verticalLayoutBuildDelta: Long?,
    val imageDrawCount: Long?,
)

data class KumiNativeProfileReportedInvariants(
    val noCoreRelayoutDuringMeasurement: Boolean?,
    val noHostShapingDuringMeasurement: Boolean?,
    val noAccessibilityExtractionInScrollProfile: Boolean?,
    val noVisibleBufferGrowthAfterWarmup: Boolean?,
    val displayAndDrawSamplesPresent: Boolean?,
    val drawPresentInEveryQuarter: Boolean?,
    val drawToCallbackRatioAtLeastHalf: Boolean?,
    val scrollDistancePositive: Boolean?,
    val accessibilityPairsPresentInEveryQuarter: Boolean?,
    val firstQueriesExtractOneNonEmptyTree: Boolean?,
    val cachedQueriesReuseExtraction: Boolean?,
)

data class KumiNativeProfileFootprint(
    val metric: String,
    val beforeWarmupBytes: Long?,
    val afterMeasurementBytes: Long?,
    val deltaBytes: Long?,
)

data class KumiNativeProfileBaselineEligibility(
    val physicalDevice: Boolean?,
    val lowPowerModeDisabled: Boolean?,
    val cleanGitTree: Boolean?,
    val displayModeStable: Boolean?,
    val requestedOrScheduledCadenceAtLeast115Hz: Boolean?,
    val eligibleFor120HzBaseline: Boolean?,
)

class KumiNativeProfileResult internal constructor(internal val root: JSONObject) {
    var runId: String
        get() = root.getString("runId")
        set(value) { root.put("runId", value) }

    val status: KumiNativeProfileStatus
        get() = KumiNativeProfileStatus.entries.first { it.wireValue == root.getString("status") }

    val profile: KumiNativeProfileKind?
        get() = root.nullableString("profile")?.let { wireValue ->
            KumiNativeProfileKind.entries.first { it.wireValue == wireValue }
        }

    val error: KumiNativeProfileError?
        get() = if (root.isNull("error")) {
            null
        } else {
            root.getJSONObject("error").let {
                KumiNativeProfileError(
                    KumiNativeProfileFailureStage.entries.first { stage -> stage.wireValue == it.getString("stage") },
                    it.getString("message"),
                )
            }
        }

    val fixture: KumiNativeProfileFixture
        get() = root.getJSONObject("fixture").let {
            KumiNativeProfileFixture(
                it.nullableString("name"),
                it.nullableInt("repetitions"),
                it.nullableString("utf8Sha256"),
            )
        }

    val configuration: KumiNativeProfileConfigurationObservation
        get() = root.getJSONObject("configuration").let {
            KumiNativeProfileConfigurationObservation(
                it.nullableLong("warmupDurationNs"),
                it.nullableLong("measureDurationNs"),
                it.nullableDouble("scrollSpeedLogicalPxPerSecond"),
                it.nullableLong("accessibilityCadenceNs"),
                it.nullableInt("sampleCapacity"),
            )
        }

    val environment: KumiNativeProfileEnvironmentObservation
        get() = root.getJSONObject("environment").let {
            KumiNativeProfileEnvironmentObservation(
                it.nullableString("thermalState"),
                it.nullableBoolean("lowPowerMode"),
                it.nullableString("powerSource"),
            )
        }

    var platform: KumiNativeProfilePlatform
        get() = root.getJSONObject("platform").let {
            KumiNativeProfilePlatform(
                KumiNativeProfilePlatformName.entries.first { value -> value.wireValue == it.getString("name") },
                it.getString("osVersion"),
                it.getString("deviceModel"),
                it.getBoolean("isSimulatorOrEmulator"),
            )
        }
        set(value) {
            root.put("platform", JSONObject().apply {
                put("name", value.name.wireValue)
                put("osVersion", value.osVersion)
                put("deviceModel", value.deviceModel)
                put("isSimulatorOrEmulator", value.isSimulatorOrEmulator)
            })
        }

    var build: KumiNativeProfileBuild
        get() = root.getJSONObject("build").let {
            KumiNativeProfileBuild(
                it.getString("gitRevision"),
                it.getString("gitTreeState"),
                it.getString("appVersion"),
                it.getString("buildConfiguration"),
                it.getInt("ffiAbiVersion"),
                it.getInt("profileHarnessVersion"),
            )
        }
        set(value) {
            root.put("build", JSONObject().apply {
                put("gitRevision", value.gitRevision)
                put("gitTreeState", value.gitTreeState)
                put("appVersion", value.appVersion)
                put("buildConfiguration", value.buildConfiguration)
                put("ffiAbiVersion", value.ffiAbiVersion)
                put("profileHarnessVersion", value.profileHarnessVersion)
            })
        }

    var display: KumiNativeProfileDisplay
        get() = root.getJSONObject("display").toDisplay()
        set(value) { root.put("display", value.toJSON()) }

    val scroll: KumiNativeProfileScroll
        get() = root.getJSONObject("scroll").toScroll()

    val accessibility: KumiNativeProfileAccessibility
        get() = root.getJSONObject("accessibility").toAccessibility()

    val counters: KumiNativeProfileCounters
        get() = root.getJSONObject("counters").let {
            KumiNativeProfileCounters(
                it.nullableLong("coreRelayoutAttemptDelta"),
                it.nullableLong("hostShaperInvocationDelta"),
                it.nullableLong("visibleBufferResizeDelta"),
                it.nullableLong("verticalLayoutBuildDelta"),
                it.nullableLong("imageDrawCount"),
            )
        }

    val invariants: KumiNativeProfileReportedInvariants
        get() = root.getJSONObject("invariants").toReportedInvariants()

    val measurementNotes: List<String>
        get() = root.getJSONArray("measurementNotes").let { array ->
            List(array.length()) { array.getString(it) }
        }

    var footprint: KumiNativeProfileFootprint
        get() = root.getJSONObject("footprint").let {
            KumiNativeProfileFootprint(
                it.getString("metric"),
                it.nullableLong("beforeWarmupBytes"),
                it.nullableLong("afterMeasurementBytes"),
                it.nullableLong("deltaBytes"),
            )
        }
        set(value) {
            root.put("footprint", JSONObject().apply {
                putNullable("metric", value.metric)
                putNullable("beforeWarmupBytes", value.beforeWarmupBytes)
                putNullable("afterMeasurementBytes", value.afterMeasurementBytes)
                putNullable("deltaBytes", value.deltaBytes)
            })
        }

    var baselineEligibility: KumiNativeProfileBaselineEligibility
        get() = root.getJSONObject("baselineEligibility").let {
            KumiNativeProfileBaselineEligibility(
                it.nullableBoolean("physicalDevice"),
                it.nullableBoolean("lowPowerModeDisabled"),
                it.nullableBoolean("cleanGitTree"),
                it.nullableBoolean("displayModeStable"),
                it.nullableBoolean("requestedOrScheduledCadenceAtLeast115Hz"),
                it.nullableBoolean("eligibleFor120HzBaseline"),
            )
        }
        set(value) {
            root.put("baselineEligibility", JSONObject().apply {
                putNullable("physicalDevice", value.physicalDevice)
                putNullable("lowPowerModeDisabled", value.lowPowerModeDisabled)
                putNullable("cleanGitTree", value.cleanGitTree)
                putNullable("displayModeStable", value.displayModeStable)
                putNullable("requestedOrScheduledCadenceAtLeast115Hz", value.requestedOrScheduledCadenceAtLeast115Hz)
                putNullable("eligibleFor120HzBaseline", value.eligibleFor120HzBaseline)
            })
        }
}

object KumiNativeProfileJSON {
    private val objectKeys = mapOf(
        "\$" to setOf(
            "schemaVersion", "runId", "status", "error", "platform", "profile", "fixture", "build",
            "configuration", "environment", "display", "scroll", "accessibility", "footprint", "counters",
            "invariants", "baselineEligibility", "measurementNotes",
        ),
        "platform" to setOf("name", "osVersion", "deviceModel", "isSimulatorOrEmulator"),
        "fixture" to setOf("name", "repetitions", "utf8Sha256"),
        "build" to setOf("gitRevision", "gitTreeState", "appVersion", "buildConfiguration", "ffiAbiVersion", "profileHarnessVersion"),
        "configuration" to setOf("warmupDurationNs", "measureDurationNs", "scrollSpeedLogicalPxPerSecond", "accessibilityCadenceNs", "sampleCapacity"),
        "environment" to setOf("thermalState", "lowPowerMode", "powerSource"),
        "display" to setOf(
            "maximumRefreshRateHz", "activeDisplayModeRefreshRateHz", "observedEffectiveRefreshRateHz", "requestedFrameRateRangeHz",
            "cadenceSource", "nominalPeriodNs", "callbackStartOffsetNs", "callbackIntervalNs", "scheduledPeriodNs", "displayModeId",
            "displayModeRefreshRateHz", "displayModeChangeCount", "sampleOverflowCount", "summaryMs", "estimatedMissedPeriods",
            "missedEstimateUnavailableReason",
        ),
        "scroll" to setOf(
            "viewportWidthLogicalPx", "viewportHeightLogicalPx", "contentHeightLogicalPx", "startOffsetLogicalPx", "endOffsetLogicalPx",
            "absoluteDistanceLogicalPx", "drawStartOffsetNs", "drawDurationNs", "drawSampleOverflowCount", "drawSummaryMs",
            "visibleLookupStartOffsetNs", "visibleLookupDurationNs", "visibleLookupSampleOverflowCount", "visibleLookupSummaryMs",
            "drawCountByQuarter",
        ),
        "accessibility" to setOf(
            "queryPairCount", "queryPairStartOffsetNs", "firstQueryDurationNs", "cachedQueryDurationNs", "itemCount",
            "firstQueryExtractionDelta", "cachedQueryExtractionDelta", "sampleOverflowCount", "firstQuerySummaryMs",
            "cachedQuerySummaryMs", "extractionAttemptDelta",
        ),
        "footprint" to setOf("metric", "beforeWarmupBytes", "afterMeasurementBytes", "deltaBytes"),
        "counters" to setOf("coreRelayoutAttemptDelta", "hostShaperInvocationDelta", "visibleBufferResizeDelta", "verticalLayoutBuildDelta", "imageDrawCount"),
        "invariants" to setOf(
            "noCoreRelayoutDuringMeasurement", "noHostShapingDuringMeasurement", "noAccessibilityExtractionInScrollProfile",
            "noVisibleBufferGrowthAfterWarmup", "displayAndDrawSamplesPresent", "drawPresentInEveryQuarter",
            "drawToCallbackRatioAtLeastHalf", "scrollDistancePositive", "accessibilityPairsPresentInEveryQuarter",
            "firstQueriesExtractOneNonEmptyTree", "cachedQueriesReuseExtraction",
        ),
        "baselineEligibility" to setOf(
            "physicalDevice", "lowPowerModeDisabled", "cleanGitTree", "displayModeStable",
            "requestedOrScheduledCadenceAtLeast115Hz", "eligibleFor120HzBaseline",
        ),
    )

    internal fun createValidated(
        runId: String,
        status: KumiNativeProfileStatus,
        error: KumiNativeProfileError?,
        platform: KumiNativeProfilePlatform,
        profile: KumiNativeProfileKind,
        fixture: KumiNativeProfileFixture,
        build: KumiNativeProfileBuild,
        configuration: KumiNativeProfileConfigurationObservation,
        environment: KumiNativeProfileEnvironmentObservation,
        display: KumiNativeProfileDisplay,
        scroll: KumiNativeProfileScroll,
        accessibility: KumiNativeProfileAccessibility,
        footprint: KumiNativeProfileFootprint,
        counters: KumiNativeProfileCounters,
        invariants: KumiNativeProfileReportedInvariants,
        baselineEligibility: KumiNativeProfileBaselineEligibility,
        measurementNotes: List<String>,
    ): KumiNativeProfileResult {
        val root = JSONObject().apply {
            put("schemaVersion", 1)
            put("runId", runId)
            put("status", status.wireValue)
            putNullable("error", error?.let { value ->
                JSONObject().apply {
                    put("stage", value.stage.wireValue)
                    put("message", value.message)
                }
            })
            put("platform", JSONObject().apply {
                put("name", platform.name.wireValue)
                put("osVersion", platform.osVersion)
                put("deviceModel", platform.deviceModel)
                put("isSimulatorOrEmulator", platform.isSimulatorOrEmulator)
            })
            put("profile", profile.wireValue)
            put("fixture", JSONObject().apply {
                putNullable("name", fixture.name)
                putNullable("repetitions", fixture.repetitions)
                putNullable("utf8Sha256", fixture.utf8Sha256)
            })
            put("build", JSONObject().apply {
                put("gitRevision", build.gitRevision)
                put("gitTreeState", build.gitTreeState)
                put("appVersion", build.appVersion)
                put("buildConfiguration", build.buildConfiguration)
                put("ffiAbiVersion", build.ffiAbiVersion)
                put("profileHarnessVersion", build.profileHarnessVersion)
            })
            put("configuration", JSONObject().apply {
                putNullable("warmupDurationNs", configuration.warmupDurationNs)
                putNullable("measureDurationNs", configuration.measureDurationNs)
                putNullable("scrollSpeedLogicalPxPerSecond", configuration.scrollSpeedLogicalPxPerSecond)
                putNullable("accessibilityCadenceNs", configuration.accessibilityCadenceNs)
                putNullable("sampleCapacity", configuration.sampleCapacity)
            })
            put("environment", JSONObject().apply {
                putNullable("thermalState", environment.thermalState)
                putNullable("lowPowerMode", environment.lowPowerMode)
                putNullable("powerSource", environment.powerSource)
            })
            put("display", display.toJSON())
            put("scroll", scroll.toJSON())
            put("accessibility", accessibility.toJSON())
            put("footprint", JSONObject().apply {
                put("metric", footprint.metric)
                putNullable("beforeWarmupBytes", footprint.beforeWarmupBytes)
                putNullable("afterMeasurementBytes", footprint.afterMeasurementBytes)
                putNullable("deltaBytes", footprint.deltaBytes)
            })
            put("counters", JSONObject().apply {
                putNullable("coreRelayoutAttemptDelta", counters.coreRelayoutAttemptDelta)
                putNullable("hostShaperInvocationDelta", counters.hostShaperInvocationDelta)
                putNullable("visibleBufferResizeDelta", counters.visibleBufferResizeDelta)
                putNullable("verticalLayoutBuildDelta", counters.verticalLayoutBuildDelta)
                putNullable("imageDrawCount", counters.imageDrawCount)
            })
            put("invariants", invariants.toJSON())
            put("baselineEligibility", JSONObject().apply {
                putNullable("physicalDevice", baselineEligibility.physicalDevice)
                putNullable("lowPowerModeDisabled", baselineEligibility.lowPowerModeDisabled)
                putNullable("cleanGitTree", baselineEligibility.cleanGitTree)
                putNullable("displayModeStable", baselineEligibility.displayModeStable)
                putNullable(
                    "requestedOrScheduledCadenceAtLeast115Hz",
                    baselineEligibility.requestedOrScheduledCadenceAtLeast115Hz,
                )
                putNullable("eligibleFor120HzBaseline", baselineEligibility.eligibleFor120HzBaseline)
            })
            put("measurementNotes", JSONArray(measurementNotes))
        }
        return KumiNativeProfileResult(root).also { validate(root) }
    }

    fun decodeAndValidate(json: String): KumiNativeProfileResult {
        val result = KumiNativeProfileResult(JSONObject(json))
        validate(result.root)
        return result
    }

    fun encodeValidated(result: KumiNativeProfileResult): ByteArray {
        validate(result.root)
        return result.root.toString().toByteArray(Charsets.UTF_8)
    }

    private fun validate(root: JSONObject) {
        requireExactKeys(root, objectKeys.getValue("\$"), "\$")
        for ((name, keys) in objectKeys) {
            if (name != "\$") requireExactKeys(root.getJSONObject(name), keys, "\$.${name}")
        }
        requireArraysBounded(root)
        KumiNativeProfileSemanticValidator.validate(root)
    }

    private fun requireExactKeys(value: JSONObject, expected: Set<String>, path: String) {
        val actual = value.keys().asSequence().toSet()
        require(actual == expected) { "${path} keys differ: expected ${expected - actual}, unexpected ${actual - expected}" }
    }

    private fun requireArraysBounded(value: Any?) {
        when (value) {
            is JSONObject -> value.keys().forEach { requireArraysBounded(value.get(it)) }
            is JSONArray -> {
                require(value.length() <= 8_192)
                repeat(value.length()) { requireArraysBounded(value.get(it)) }
            }
        }
    }
}

private fun JSONObject.toDisplay(): KumiNativeProfileDisplay = KumiNativeProfileDisplay(
    nullableDouble("maximumRefreshRateHz"),
    nullableDouble("activeDisplayModeRefreshRateHz"),
    nullableDouble("observedEffectiveRefreshRateHz"),
    getJSONObject("requestedFrameRateRangeHz").let {
        KumiNativeProfileRequestedFrameRateRangeHz(
            it.nullableDouble("min"),
            it.nullableDouble("max"),
            it.nullableDouble("preferred"),
        )
    },
    nullableString("cadenceSource"),
    nullableLong("nominalPeriodNs"),
    longList("callbackStartOffsetNs"),
    longList("callbackIntervalNs"),
    longList("scheduledPeriodNs"),
    longList("displayModeId"),
    doubleList("displayModeRefreshRateHz"),
    nullableLong("displayModeChangeCount"),
    nullableLong("sampleOverflowCount"),
    nullableSummary("summaryMs"),
    nullableLong("estimatedMissedPeriods"),
    nullableString("missedEstimateUnavailableReason"),
)

private fun KumiNativeProfileDisplay.toJSON(): JSONObject = JSONObject().apply {
    putNullable("maximumRefreshRateHz", maximumRefreshRateHz)
    putNullable("activeDisplayModeRefreshRateHz", activeDisplayModeRefreshRateHz)
    putNullable("observedEffectiveRefreshRateHz", observedEffectiveRefreshRateHz)
    put("requestedFrameRateRangeHz", JSONObject().apply {
        putNullable("min", requestedFrameRateRangeHz.min)
        putNullable("max", requestedFrameRateRangeHz.max)
        putNullable("preferred", requestedFrameRateRangeHz.preferred)
    })
    putNullable("cadenceSource", cadenceSource)
    putNullable("nominalPeriodNs", nominalPeriodNs)
    put("callbackStartOffsetNs", JSONArray(callbackStartOffsetNs))
    put("callbackIntervalNs", JSONArray(callbackIntervalNs))
    put("scheduledPeriodNs", JSONArray(scheduledPeriodNs))
    put("displayModeId", JSONArray(displayModeId))
    put("displayModeRefreshRateHz", JSONArray(displayModeRefreshRateHz))
    putNullable("displayModeChangeCount", displayModeChangeCount)
    putNullable("sampleOverflowCount", sampleOverflowCount)
    putNullable("summaryMs", summaryMs?.toJSON())
    putNullable("estimatedMissedPeriods", estimatedMissedPeriods)
    putNullable("missedEstimateUnavailableReason", missedEstimateUnavailableReason)
}

private fun KumiNativeProfileScroll.toJSON(): JSONObject = JSONObject().apply {
    putNullable("viewportWidthLogicalPx", viewportWidthLogicalPx)
    putNullable("viewportHeightLogicalPx", viewportHeightLogicalPx)
    putNullable("contentHeightLogicalPx", contentHeightLogicalPx)
    putNullable("startOffsetLogicalPx", startOffsetLogicalPx)
    putNullable("endOffsetLogicalPx", endOffsetLogicalPx)
    putNullable("absoluteDistanceLogicalPx", absoluteDistanceLogicalPx)
    put("drawStartOffsetNs", JSONArray(drawStartOffsetNs))
    put("drawDurationNs", JSONArray(drawDurationNs))
    putNullable("drawSampleOverflowCount", drawSampleOverflowCount)
    putNullable("drawSummaryMs", drawSummaryMs?.toJSON())
    put("visibleLookupStartOffsetNs", JSONArray(visibleLookupStartOffsetNs))
    put("visibleLookupDurationNs", JSONArray(visibleLookupDurationNs))
    putNullable("visibleLookupSampleOverflowCount", visibleLookupSampleOverflowCount)
    putNullable("visibleLookupSummaryMs", visibleLookupSummaryMs?.toJSON())
    put("drawCountByQuarter", JSONArray(drawCountByQuarter))
}

private fun KumiNativeProfileAccessibility.toJSON(): JSONObject = JSONObject().apply {
    putNullable("queryPairCount", queryPairCount)
    put("queryPairStartOffsetNs", JSONArray(queryPairStartOffsetNs))
    put("firstQueryDurationNs", JSONArray(firstQueryDurationNs))
    put("cachedQueryDurationNs", JSONArray(cachedQueryDurationNs))
    put("itemCount", JSONArray(itemCount))
    put("firstQueryExtractionDelta", JSONArray(firstQueryExtractionDelta))
    put("cachedQueryExtractionDelta", JSONArray(cachedQueryExtractionDelta))
    putNullable("sampleOverflowCount", sampleOverflowCount)
    putNullable("firstQuerySummaryMs", firstQuerySummaryMs?.toJSON())
    putNullable("cachedQuerySummaryMs", cachedQuerySummaryMs?.toJSON())
    putNullable("extractionAttemptDelta", extractionAttemptDelta)
}

private fun KumiNativeProfileReportedInvariants.toJSON(): JSONObject = JSONObject().apply {
    putNullable("noCoreRelayoutDuringMeasurement", noCoreRelayoutDuringMeasurement)
    putNullable("noHostShapingDuringMeasurement", noHostShapingDuringMeasurement)
    putNullable("noAccessibilityExtractionInScrollProfile", noAccessibilityExtractionInScrollProfile)
    putNullable("noVisibleBufferGrowthAfterWarmup", noVisibleBufferGrowthAfterWarmup)
    putNullable("displayAndDrawSamplesPresent", displayAndDrawSamplesPresent)
    putNullable("drawPresentInEveryQuarter", drawPresentInEveryQuarter)
    putNullable("drawToCallbackRatioAtLeastHalf", drawToCallbackRatioAtLeastHalf)
    putNullable("scrollDistancePositive", scrollDistancePositive)
    putNullable("accessibilityPairsPresentInEveryQuarter", accessibilityPairsPresentInEveryQuarter)
    putNullable("firstQueriesExtractOneNonEmptyTree", firstQueriesExtractOneNonEmptyTree)
    putNullable("cachedQueriesReuseExtraction", cachedQueriesReuseExtraction)
}

private fun JSONObject.toScroll(): KumiNativeProfileScroll = KumiNativeProfileScroll(
    nullableDouble("viewportWidthLogicalPx"),
    nullableDouble("viewportHeightLogicalPx"),
    nullableDouble("contentHeightLogicalPx"),
    nullableDouble("startOffsetLogicalPx"),
    nullableDouble("endOffsetLogicalPx"),
    nullableDouble("absoluteDistanceLogicalPx"),
    longList("drawStartOffsetNs"),
    longList("drawDurationNs"),
    nullableLong("drawSampleOverflowCount"),
    nullableSummary("drawSummaryMs"),
    longList("visibleLookupStartOffsetNs"),
    longList("visibleLookupDurationNs"),
    nullableLong("visibleLookupSampleOverflowCount"),
    nullableSummary("visibleLookupSummaryMs"),
    longList("drawCountByQuarter"),
)

private fun JSONObject.toAccessibility(): KumiNativeProfileAccessibility = KumiNativeProfileAccessibility(
    nullableInt("queryPairCount"),
    longList("queryPairStartOffsetNs"),
    longList("firstQueryDurationNs"),
    longList("cachedQueryDurationNs"),
    longList("itemCount"),
    longList("firstQueryExtractionDelta"),
    longList("cachedQueryExtractionDelta"),
    nullableLong("sampleOverflowCount"),
    nullableSummary("firstQuerySummaryMs"),
    nullableSummary("cachedQuerySummaryMs"),
    nullableLong("extractionAttemptDelta"),
)

private fun JSONObject.toReportedInvariants(): KumiNativeProfileReportedInvariants =
    KumiNativeProfileReportedInvariants(
        nullableBoolean("noCoreRelayoutDuringMeasurement"),
        nullableBoolean("noHostShapingDuringMeasurement"),
        nullableBoolean("noAccessibilityExtractionInScrollProfile"),
        nullableBoolean("noVisibleBufferGrowthAfterWarmup"),
        nullableBoolean("displayAndDrawSamplesPresent"),
        nullableBoolean("drawPresentInEveryQuarter"),
        nullableBoolean("drawToCallbackRatioAtLeastHalf"),
        nullableBoolean("scrollDistancePositive"),
        nullableBoolean("accessibilityPairsPresentInEveryQuarter"),
        nullableBoolean("firstQueriesExtractOneNonEmptyTree"),
        nullableBoolean("cachedQueriesReuseExtraction"),
    )

private fun JSONObject.nullableSummary(key: String): KumiNativeProfileSummaryMs? =
    if (isNull(key)) null else getJSONObject(key).let {
        KumiNativeProfileSummaryMs(it.getDouble("p50"), it.getDouble("p95"), it.getDouble("p99"), it.getDouble("max"))
    }

private fun KumiNativeProfileSummaryMs.toJSON(): JSONObject = JSONObject().apply {
    put("p50", p50)
    put("p95", p95)
    put("p99", p99)
    put("max", max)
}

private fun JSONObject.longList(key: String): List<Long> = getJSONArray(key).let { array ->
    List(array.length()) { array.getLong(it) }
}

private fun JSONObject.doubleList(key: String): List<Double> = getJSONArray(key).let { array ->
    List(array.length()) { array.getDouble(it) }
}

private fun JSONObject.nullableString(key: String): String? = if (isNull(key)) null else getString(key)
private fun JSONObject.nullableInt(key: String): Int? = if (isNull(key)) null else getInt(key)
private fun JSONObject.nullableLong(key: String): Long? = if (isNull(key)) null else getLong(key)
private fun JSONObject.nullableDouble(key: String): Double? = if (isNull(key)) null else getDouble(key)
private fun JSONObject.nullableBoolean(key: String): Boolean? = if (isNull(key)) null else getBoolean(key)
private fun JSONObject.putNullable(key: String, value: Any?) { put(key, value ?: JSONObject.NULL) }
