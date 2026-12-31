package dev.kumi.sample

import android.app.Activity
import android.content.Intent
import android.util.Log
import dev.kumi.KumiNativeScrollView

object KumiNativeProfileLaunch {
    private const val PROFILE_EXTRA = KumiNativeDemoActivity.PROFILE_EXTRA
    private const val RUN_ID_EXTRA = "dev.kumi.sample.RUN_ID"
    private const val WARMUP_MS_EXTRA = "dev.kumi.sample.WARMUP_MS"
    private const val MEASURE_MS_EXTRA = "dev.kumi.sample.MEASURE_MS"
    private const val SCROLL_SPEED_EXTRA = "dev.kumi.sample.SCROLL_SPEED"
    private const val ACCESSIBILITY_CADENCE_MS_EXTRA = "dev.kumi.sample.ACCESSIBILITY_CADENCE_MS"

    private var controller: KumiNativeProfileController? = null

    fun start(activity: Activity, scrollView: KumiNativeScrollView) {
        if (!activity.intent.hasExtra(PROFILE_EXTRA)) return
        val launch = runCatching { parse(activity.intent) }.getOrElse { error ->
            emitLaunchFailure(activity.intent, error.message ?: "invalid profile launch configuration")
            return
        }
        controller?.stop()
        controller = KumiNativeProfileController(activity, scrollView, launch).also { it.start() }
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

    private fun parse(intent: Intent): KumiNativeProfileLaunchConfiguration {
        val profileValue = intent.getStringExtra(PROFILE_EXTRA)
            ?: error("missing profile")
        val profile = KumiNativeProfileKind.entries.singleOrNull { it.wireValue == profileValue }
            ?: error("profile must be scroll or accessibility")
        val runId = intent.getStringExtra(RUN_ID_EXTRA)?.takeIf { it.isNotBlank() }
            ?: error("missing run id")
        val warmupMs = intent.longExtra(WARMUP_MS_EXTRA, 2_000L)
        val measureMs = intent.longExtra(MEASURE_MS_EXTRA, 10_000L)
        val scrollSpeed = intent.doubleExtra(SCROLL_SPEED_EXTRA, 600.0)
        val cadenceMs = intent.longExtra(ACCESSIBILITY_CADENCE_MS_EXTRA, 250L)
        val configuration = KumiNativeProfileConfiguration.validated(
            profile = profile,
            warmupDurationNs = Math.multiplyExact(warmupMs, 1_000_000L),
            measureDurationNs = Math.multiplyExact(measureMs, 1_000_000L),
            scrollSpeedLogicalPxPerSecond = scrollSpeed,
            accessibilityCadenceNs = Math.multiplyExact(cadenceMs, 1_000_000L),
        )
        return KumiNativeProfileLaunchConfiguration(runId, profile, configuration)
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
        val marker = KumiNativeProfileOutput.marker(
            runId = intent.getStringExtra(RUN_ID_EXTRA) ?: "unknown",
            profile = intent.getStringExtra(PROFILE_EXTRA),
            status = KumiNativeProfileStatus.FAILED.wireValue,
            errorStage = KumiNativeProfileFailureStage.LAUNCH_CONFIGURATION.wireValue,
            path = null,
        )
        Log.e("KumiNativeProfile", "$error\n$marker")
    }
}

data class KumiNativeProfileLaunchConfiguration(
    val runId: String,
    val profile: KumiNativeProfileKind,
    val configuration: KumiNativeProfileConfiguration,
)

data class KumiNativeProfileBuildMetadata(
    val gitRevision: String,
    val gitTreeState: String,
    val fixtureSha256: String,
    val harnessVersion: Int,
)

fun interface KumiNativeProfileMetadataProvider {
    fun current(): KumiNativeProfileBuildMetadata
}

object KumiNativeProfileMetadata {
    private val production = KumiNativeProfileMetadataProvider {
        KumiNativeProfileBuildMetadata(
            BuildConfig.kumiGitRevision,
            BuildConfig.kumiGitTreeState,
            BuildConfig.kumiFixtureSha256,
            BuildConfig.kumiProfileHarnessVersion,
        )
    }

    @Volatile
    var providerForInstrumentation: KumiNativeProfileMetadataProvider? = null

    fun current(): KumiNativeProfileBuildMetadata =
        (providerForInstrumentation ?: production).current()
}
