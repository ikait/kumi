package dev.pine.sample

import android.app.Activity
import android.content.Intent
import android.util.Log

object PineNativeProfileLaunch {
    private const val PROFILE_EXTRA = PineNativeDemoActivity.PROFILE_EXTRA
    private const val RUN_ID_EXTRA = "dev.pine.sample.RUN_ID"
    private const val WARMUP_MS_EXTRA = "dev.pine.sample.WARMUP_MS"
    private const val MEASURE_MS_EXTRA = "dev.pine.sample.MEASURE_MS"
    private const val SCROLL_SPEED_EXTRA = "dev.pine.sample.SCROLL_SPEED"
    private const val ACCESSIBILITY_CADENCE_MS_EXTRA = "dev.pine.sample.ACCESSIBILITY_CADENCE_MS"

    private var controller: PineNativeProfileController? = null

    fun start(activity: Activity, scrollView: PineNativeScrollView) {
        if (!activity.intent.hasExtra(PROFILE_EXTRA)) return
        val launch = runCatching { parse(activity.intent) }.getOrElse { error ->
            emitLaunchFailure(activity.intent, error.message ?: "invalid profile launch configuration")
            return
        }
        controller?.stop()
        controller = PineNativeProfileController(activity, scrollView, launch).also { it.start() }
    }

    fun layout(activity: Activity, operation: () -> Unit) {
        val owner = controller?.takeIf { it.activity === activity }
        if (owner == null) {
            operation()
            return
        }
        try {
            operation()
        } catch (error: Throwable) {
            owner.reportLayoutFailure(error)
        }
    }

    fun interrupt(activity: Activity) {
        controller?.takeIf { it.activity === activity }?.interrupt()
    }

    fun stop(activity: Activity) {
        controller?.takeIf { it.activity === activity }?.let {
            it.stop()
            controller = null
        }
    }

    private fun parse(intent: Intent): PineNativeProfileLaunchConfiguration {
        val profileValue = intent.getStringExtra(PROFILE_EXTRA)
            ?: error("missing profile")
        val profile = PineNativeProfileKind.entries.singleOrNull { it.wireValue == profileValue }
            ?: error("profile must be scroll or accessibility")
        val runId = intent.getStringExtra(RUN_ID_EXTRA)?.takeIf { it.isNotBlank() }
            ?: error("missing run id")
        val warmupMs = intent.longExtra(WARMUP_MS_EXTRA, 2_000L)
        val measureMs = intent.longExtra(MEASURE_MS_EXTRA, 10_000L)
        val scrollSpeed = intent.doubleExtra(SCROLL_SPEED_EXTRA, 600.0)
        val cadenceMs = intent.longExtra(ACCESSIBILITY_CADENCE_MS_EXTRA, 250L)
        val configuration = PineNativeProfileConfiguration.validated(
            profile = profile,
            warmupDurationNs = Math.multiplyExact(warmupMs, 1_000_000L),
            measureDurationNs = Math.multiplyExact(measureMs, 1_000_000L),
            scrollSpeedLogicalPxPerSecond = scrollSpeed,
            accessibilityCadenceNs = Math.multiplyExact(cadenceMs, 1_000_000L),
        )
        return PineNativeProfileLaunchConfiguration(runId, profile, configuration)
    }

    private fun Intent.longExtra(name: String, default: Long): Long {
        if (!hasExtra(name)) return default
        return when (val value = extras?.get(name)) {
            is Number -> value.toLong()
            is String -> value.toLongOrNull()
            else -> null
        }?.takeIf { it > 0 } ?: error("$name must be a positive integer")
    }

    private fun Intent.doubleExtra(name: String, default: Double): Double {
        if (!hasExtra(name)) return default
        return when (val value = extras?.get(name)) {
            is Number -> value.toDouble()
            is String -> value.toDoubleOrNull()
            else -> null
        }?.takeIf { it.isFinite() && it > 0 } ?: error("$name must be a positive number")
    }

    private fun emitLaunchFailure(intent: Intent, error: String) {
        val marker = PineNativeProfileOutput.marker(
            runId = intent.getStringExtra(RUN_ID_EXTRA) ?: "unknown",
            profile = intent.getStringExtra(PROFILE_EXTRA),
            status = PineNativeProfileStatus.FAILED.wireValue,
            errorStage = PineNativeProfileFailureStage.LAUNCH_CONFIGURATION.wireValue,
            path = null,
        )
        Log.e("PineNativeProfile", "$error\n$marker")
    }
}

data class PineNativeProfileLaunchConfiguration(
    val runId: String,
    val profile: PineNativeProfileKind,
    val configuration: PineNativeProfileConfiguration,
)

data class PineNativeProfileBuildMetadata(
    val gitRevision: String,
    val gitTreeState: String,
    val fixtureSha256: String,
    val harnessVersion: Int,
)

fun interface PineNativeProfileMetadataProvider {
    fun current(): PineNativeProfileBuildMetadata
}

object PineNativeProfileMetadata {
    private val production = PineNativeProfileMetadataProvider {
        PineNativeProfileBuildMetadata(
            BuildConfig.pineGitRevision,
            BuildConfig.pineGitTreeState,
            BuildConfig.pineFixtureSha256,
            BuildConfig.pineProfileHarnessVersion,
        )
    }

    @Volatile
    var providerForInstrumentation: PineNativeProfileMetadataProvider? = null

    fun current(): PineNativeProfileBuildMetadata =
        (providerForInstrumentation ?: production).current()
}
