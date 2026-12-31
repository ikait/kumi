package dev.kumi.sample

import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardCopyOption.REPLACE_EXISTING

private const val REVISION = "cbe0f21d7d52d6295d3de7fe67823317e8a6c750"
private const val FIXTURE_SHA = "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4"

private val measurementNotes = listOf(
    "callback intervals are not panel presentation timestamps",
    "probe overhead is not subtracted",
)

private val outputOperations = KumiNativeProfileAtomicWriter.Operations(
    createDirectories = { directory -> directory.isDirectory || directory.mkdirs() },
    writeAndSync = { file, bytes ->
        FileOutputStream(file).use { stream ->
            stream.write(bytes)
            stream.fd.sync()
        }
    },
    replace = { source, target ->
        Files.move(source.toPath(), target.toPath(), ATOMIC_MOVE, REPLACE_EXISTING)
    },
    delete = File::delete,
)

private fun configuration(): KumiNativeProfileConfigurationObservation {
    val validated = KumiNativeProfileConfiguration.validated(
        profile = KumiNativeProfileKind.SCROLL,
        warmupDurationNs = 2_000_000_000,
        measureDurationNs = 10_000_000_000,
        scrollSpeedLogicalPxPerSecond = 600.0,
        accessibilityCadenceNs = 250_000_000,
    )
    return KumiNativeProfileConfigurationObservation(
        validated.warmupDurationNs,
        validated.measureDurationNs,
        validated.scrollSpeedLogicalPxPerSecond,
        validated.accessibilityCadenceNs,
        validated.sampleCapacity,
    )
}

private fun platform() = KumiNativeProfilePlatform(
    KumiNativeProfilePlatformName.ANDROID,
    "16",
    "Android SDK built for arm64",
    false,
)

private fun build() = KumiNativeProfileBuild(
    REVISION,
    "clean",
    "1.0",
    "profileDebug",
    11,
    1,
)

private fun fixture() = KumiNativeProfileFixture(
    "long-xhtml-horizontal",
    64,
    FIXTURE_SHA,
)

private fun emptyDisplay() = KumiNativeProfileDisplay(
    null, null, null,
    KumiNativeProfileRequestedFrameRateRangeHz(null, null, null),
    null, null,
    emptyList(), emptyList(), emptyList(), emptyList(), emptyList(),
    null, null, null, null, null,
)

private fun emptyScroll() = KumiNativeProfileScroll(
    null, null, null, null, null, null,
    emptyList(), emptyList(), null, null,
    emptyList(), emptyList(), null, null, emptyList(),
)

private fun emptyAccessibility() = KumiNativeProfileAccessibility(
    null,
    emptyList(), emptyList(), emptyList(), emptyList(), emptyList(), emptyList(),
    null, null, null, null,
)

private fun emptyCounters() = KumiNativeProfileCounters(null, null, null, null, null)

private fun emptyInvariants() = KumiNativeProfileReportedInvariants(
    null, null, null, null, null, null, null, null, null, null, null,
)

private fun emptyEligibility() = KumiNativeProfileBaselineEligibility(
    null, null, null, null, null, null,
)

private fun failedLayout(): KumiNativeProfileResult = KumiNativeProfileJSON.createValidated(
    runId = "22222222-2222-4222-8222-222222222222",
    status = KumiNativeProfileStatus.FAILED,
    error = KumiNativeProfileError(KumiNativeProfileFailureStage.LAYOUT, "native layout failed"),
    platform = platform(),
    profile = KumiNativeProfileKind.SCROLL,
    fixture = fixture(),
    build = build(),
    configuration = configuration(),
    environment = KumiNativeProfileEnvironmentObservation(null, null, null),
    display = emptyDisplay(),
    scroll = emptyScroll(),
    accessibility = emptyAccessibility(),
    footprint = KumiNativeProfileFootprint("unavailable", null, null, null),
    counters = emptyCounters(),
    invariants = emptyInvariants(),
    baselineEligibility = emptyEligibility(),
    measurementNotes = measurementNotes,
)

private fun passingScroll(): KumiNativeProfileResult {
    val displaySummary = KumiNativeProfileStatistics.summaryMilliseconds(longArrayOf(8_333_000))
    val drawSummary = KumiNativeProfileStatistics.summaryMilliseconds(
        longArrayOf(2_000_000, 2_000_000, 2_000_000, 2_000_000),
    )
    val lookupSummary = KumiNativeProfileStatistics.summaryMilliseconds(longArrayOf(20_000))
    return KumiNativeProfileJSON.createValidated(
        runId = "11111111-1111-4111-8111-111111111111",
        status = KumiNativeProfileStatus.PASSED,
        error = null,
        platform = platform(),
        profile = KumiNativeProfileKind.SCROLL,
        fixture = fixture(),
        build = build(),
        configuration = configuration(),
        environment = KumiNativeProfileEnvironmentObservation("nominal", false, "unknown"),
        display = KumiNativeProfileDisplay(
            maximumRefreshRateHz = 120.0,
            activeDisplayModeRefreshRateHz = 120.0,
            observedEffectiveRefreshRateHz = 120.0,
            requestedFrameRateRangeHz = KumiNativeProfileRequestedFrameRateRangeHz(80.0, 120.0, 120.0),
            cadenceSource = "display_mode",
            nominalPeriodNs = 8_333_333,
            callbackStartOffsetNs = listOf(0, 8_333_000),
            callbackIntervalNs = listOf(8_333_000),
            scheduledPeriodNs = emptyList(),
            displayModeId = listOf(1, 1),
            displayModeRefreshRateHz = listOf(120.0, 120.0),
            displayModeChangeCount = 0,
            sampleOverflowCount = 0,
            summaryMs = displaySummary,
            estimatedMissedPeriods = 0,
            missedEstimateUnavailableReason = null,
        ),
        scroll = KumiNativeProfileScroll(
            viewportWidthLogicalPx = 390.0,
            viewportHeightLogicalPx = 844.0,
            contentHeightLogicalPx = 5_000.0,
            startOffsetLogicalPx = 0.0,
            endOffsetLogicalPx = 1_200.0,
            absoluteDistanceLogicalPx = 1_200.0,
            drawStartOffsetNs = listOf(1_000, 2_500_001_000, 5_000_001_000, 7_500_001_000),
            drawDurationNs = listOf(2_000_000, 2_000_000, 2_000_000, 2_000_000),
            drawSampleOverflowCount = 0,
            drawSummaryMs = drawSummary,
            visibleLookupStartOffsetNs = listOf(1_100),
            visibleLookupDurationNs = listOf(20_000),
            visibleLookupSampleOverflowCount = 0,
            visibleLookupSummaryMs = lookupSummary,
            drawCountByQuarter = listOf(1, 1, 1, 1),
        ),
        accessibility = KumiNativeProfileAccessibility(
            0,
            emptyList(), emptyList(), emptyList(), emptyList(), emptyList(), emptyList(),
            0, null, null, 0,
        ),
        footprint = KumiNativeProfileFootprint("pss", 100_000_000, 101_000_000, 1_000_000),
        counters = KumiNativeProfileCounters(0, 0, 0, 0, 1),
        invariants = KumiNativeProfileReportedInvariants(
            true, true, true, true, true, true, true, true, null, null, null,
        ),
        baselineEligibility = KumiNativeProfileBaselineEligibility(
            true, true, true, true, true, true,
        ),
        measurementNotes = measurementNotes,
    )
}

fun main(arguments: Array<String>) {
    require(arguments.size == 1) { "usage: NativeProfileParityHost OUTPUT_DIR" }
    val outputDirectory = File(arguments[0]).apply { require(isDirectory || mkdirs()) }
    mapOf(
        "passing-scroll" to passingScroll(),
        "failed-layout" to failedLayout(),
    ).forEach { (name, result) ->
        KumiNativeProfileAtomicWriter.writeAtomically(
            outputDirectory,
            "kotlin-$name.json",
            KumiNativeProfileJSON.encodeValidated(result),
            outputOperations,
        )
    }
}
