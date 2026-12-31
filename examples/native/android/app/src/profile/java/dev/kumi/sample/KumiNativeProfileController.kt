package dev.kumi.sample

import android.app.Activity
import android.content.Context
import android.os.Build
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import android.view.Choreographer
import android.view.Display
import dev.kumi.KumiNativeRenderer
import dev.kumi.KumiNativeScrollView
import kotlin.math.roundToInt

fun interface KumiNativeProfileAccessibilityCountProvider {
    fun itemCount(): Int
}

class KumiNativeProfileController(
    val activity: Activity,
    private val scrollView: KumiNativeScrollView,
    private val launch: KumiNativeProfileLaunchConfiguration,
) : Choreographer.FrameCallback {
    private companion object {
        const val LAYOUT_READINESS_TIMEOUT_NS = 5_000_000_000L
    }

    private data class Counters(
        val relayout: Long,
        val shaper: Long,
        val bufferResize: Long,
        val verticalBuild: Long,
        val imageDraw: Long,
        val extraction: Long,
    )

    private val recorder = KumiNativeProfileRecorder(
        KumiNativeProfileBufferCapacities(launch.configuration.sampleCapacity),
    )
    private val choreographer = Choreographer.getInstance()
    private val buildMetadata = KumiNativeProfileMetadata.current()
    private val failureListener = KumiNativeProfileFailureListener { stage, message ->
        reportFailure(stage, message)
    }
    private val density = scrollView.resources.displayMetrics.density.coerceAtLeast(1f).toDouble()
    private var warmupStartNs = 0L
    private var previousWarmupCallbackNs = 0L
    private var previousMeasurementCallbackNs = 0L
    private var previousScrollNs = 0L
    private var nextAccessibilityQueryNs = 0L
    private var direction = 1.0
    private var logicalOffset = 0.0
    private var startOffset = 0.0
    private var endOffset = 0.0
    private var absoluteDistance = 0.0
    private var beforeWarmupBytes: Long? = null
    private var afterMeasurementBytes: Long? = null
    private var measurementCounters: Counters? = null
    private var finalCounters: Counters? = null
    private var terminal = false
    private var started = false
    private var layoutDeadlineNs = Long.MAX_VALUE
    private var frameRateRestored = false
    private var previousRequestedFrameRate: Float? = null
    private var previousPreferredRefreshRate: Float? = null
    internal var accessibilityItemCountProvider = KumiNativeProfileAccessibilityCountProvider {
        scrollView.textView.nativeAccessibilityItems.size
    }

    fun start() {
        if (started || terminal) return
        started = true
        KumiNativeProfileRecorder.current = recorder
        KumiNativeProfileFailureChannel.listener = failureListener
        layoutDeadlineNs = Math.addExact(System.nanoTime(), LAYOUT_READINESS_TIMEOUT_NS)
        if (Build.VERSION.SDK_INT >= 35) {
            previousRequestedFrameRate = scrollView.requestedFrameRate
            scrollView.setRequestedFrameRate(120f)
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val attributes = activity.window.attributes
            previousPreferredRefreshRate = attributes.preferredRefreshRate
            attributes.preferredRefreshRate = 120f
            activity.window.attributes = attributes
        }
        choreographer.postFrameCallback(this)
    }

    fun interrupt() {
        if (started && !terminal) {
            fail(
                KumiNativeProfileFailureStage.LIFECYCLE_INTERRUPTED,
                "application lifecycle interrupted measurement",
            )
        }
    }

    fun stop() {
        if (started && !terminal) {
            interrupt()
        } else if (!terminal) {
            teardown()
        }
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (terminal) return
        try {
            val nowNs = System.nanoTime()
            when (recorder.state) {
                KumiNativeProfileRecorderState.WAITING_FOR_LAYOUT -> {
                    if (layoutIsReady()) {
                        beginWarmup(nowNs)
                    } else if (nowNs >= layoutDeadlineNs) {
                        fail(KumiNativeProfileFailureStage.LAYOUT, "layout did not become scrollable before deadline")
                        return
                    }
                }
                KumiNativeProfileRecorderState.WARMING_UP -> {
                    if (!recordWarmup(nowNs)) return
                    advanceScroll(nowNs, measuring = false)
                    if (nowNs - warmupStartNs >= launch.configuration.warmupDurationNs) {
                        beginMeasurement(nowNs)
                    }
                }
                KumiNativeProfileRecorderState.MEASURING -> {
                    val elapsedNs = nowNs - recorder.measurementStartNs
                    if (elapsedNs >= launch.configuration.measureDurationNs) {
                        completeMeasurement()
                        return
                    }
                    val mode = activeMode()
                    val hasInterval = previousMeasurementCallbackNs != 0L
                    val intervalNs = if (hasInterval) nowNs - previousMeasurementCallbackNs else 0L
                    if (!recorder.recordAndroidCallback(
                            startNs = nowNs,
                            intervalNs = intervalNs,
                            hasInterval = hasInterval,
                            modeId = mode.modeId.toLong(),
                            modeRefreshRateHz = mode.refreshRate.toDouble(),
                        )
                    ) {
                        fail(KumiNativeProfileFailureStage.SAMPLE_OVERFLOW, "display sample buffer overflowed")
                        return
                    }
                    previousMeasurementCallbackNs = nowNs
                    advanceScroll(nowNs, measuring = true)
                    if (launch.profile == KumiNativeProfileKind.ACCESSIBILITY &&
                        elapsedNs >= nextAccessibilityQueryNs
                    ) {
                        measureAccessibilityPair(nowNs)
                        nextAccessibilityQueryNs = Math.addExact(
                            nextAccessibilityQueryNs,
                            launch.configuration.accessibilityCadenceNs,
                        )
                    }
                }
                KumiNativeProfileRecorderState.WRITING -> return
                KumiNativeProfileRecorderState.TERMINAL -> {
                    fail(
                        if (recorder.hasSampleOverflow) {
                            KumiNativeProfileFailureStage.SAMPLE_OVERFLOW
                        } else {
                            KumiNativeProfileFailureStage.DRAW
                        },
                        "profile recorder terminated before controller completion",
                    )
                    return
                }
            }
            if (!terminal) choreographer.postFrameCallback(this)
        } catch (error: Throwable) {
            fail(KumiNativeProfileFailureStage.DRAW, error.message ?: error.javaClass.simpleName)
        }
    }

    private fun layoutIsReady(): Boolean =
        scrollView.width > 0 &&
            scrollView.height > 0 &&
            scrollView.textView.contentHeight > scrollView.height

    private fun beginWarmup(nowNs: Long) {
        check(recorder.beginWarmup())
        warmupStartNs = nowNs
        previousWarmupCallbackNs = nowNs
        previousScrollNs = nowNs
        logicalOffset = scrollView.scrollY / density
        beforeWarmupBytes = KumiNativeProfileEnvironment.currentPssBytes()
        advanceScroll(nowNs, measuring = false)
    }

    private fun recordWarmup(nowNs: Long): Boolean {
        val interval = nowNs - previousWarmupCallbackNs
        if (interval > 0 && !recorder.recordWarmupCallbackInterval(interval)) {
            fail(KumiNativeProfileFailureStage.SAMPLE_OVERFLOW, "warm-up callback buffer overflowed")
            return false
        }
        previousWarmupCallbackNs = nowNs
        return true
    }

    internal fun overflowWarmupCallbacksForInstrumentation() {
        check(recorder.state == KumiNativeProfileRecorderState.WARMING_UP)
        var nowNs = previousWarmupCallbackNs
        repeat(launch.configuration.sampleCapacity + 1) {
            nowNs = Math.addExact(nowNs, 1L)
            if (!recordWarmup(nowNs)) return
        }
    }

    internal fun overflowDisplaySamplesForInstrumentation() {
        check(recorder.state == KumiNativeProfileRecorderState.MEASURING)
        var nowNs = System.nanoTime().coerceAtLeast(recorder.measurementStartNs)
        while (!terminal) {
            nowNs = Math.addExact(nowNs, 1L)
            val mode = activeMode()
            val hasInterval = previousMeasurementCallbackNs != 0L
            val intervalNs = if (hasInterval) nowNs - previousMeasurementCallbackNs else 0L
            if (!recorder.recordAndroidCallback(
                    startNs = nowNs,
                    intervalNs = intervalNs,
                    hasInterval = hasInterval,
                    modeId = mode.modeId.toLong(),
                    modeRefreshRateHz = mode.refreshRate.toDouble(),
                )
            ) {
                fail(KumiNativeProfileFailureStage.SAMPLE_OVERFLOW, "display sample buffer overflowed")
                return
            }
            previousMeasurementCallbackNs = nowNs
        }
    }

    internal fun overflowAccessibilitySamplesForInstrumentation() {
        check(launch.profile == KumiNativeProfileKind.ACCESSIBILITY)
        check(recorder.state == KumiNativeProfileRecorderState.MEASURING)
        var nowNs = System.nanoTime().coerceAtLeast(recorder.measurementStartNs)
        while (!terminal) {
            nowNs = Math.addExact(nowNs, 1L)
            when (recorder.recordAccessibilityPair(nowNs, 2L, 1L, 3L, 1L, 0L)) {
                KumiNativeProfileSampleResult.ACCEPTED -> Unit
                KumiNativeProfileSampleResult.OUTSIDE_MEASUREMENT -> error("instrumentation sample left measurement window")
                KumiNativeProfileSampleResult.TERMINAL -> {
                    fail(KumiNativeProfileFailureStage.SAMPLE_OVERFLOW, "accessibility sample buffer overflowed")
                    return
                }
            }
        }
    }

    private fun beginMeasurement(nowNs: Long) {
        check(recorder.beginMeasurement(nowNs, launch.configuration.measureDurationNs))
        previousMeasurementCallbackNs = 0L
        previousScrollNs = nowNs
        nextAccessibilityQueryNs = 0L
        startOffset = logicalOffset
        endOffset = logicalOffset
        absoluteDistance = 0.0
        measurementCounters = counters()
    }

    private fun advanceScroll(nowNs: Long, measuring: Boolean) {
        val maximumOffset = ((scrollView.textView.contentHeight - scrollView.height).coerceAtLeast(0)) / density
        if (maximumOffset <= 0.0 || nowNs < previousScrollNs) return
        val distance = (nowNs - previousScrollNs).toDouble() *
            launch.configuration.scrollSpeedLogicalPxPerSecond / 1_000_000_000.0
        previousScrollNs = nowNs
        var remaining = distance
        while (remaining > 0.0) {
            val boundaryDistance = if (direction > 0) maximumOffset - logicalOffset else logicalOffset
            if (remaining <= boundaryDistance) {
                logicalOffset += remaining * direction
                remaining = 0.0
            } else {
                logicalOffset = if (direction > 0) maximumOffset else 0.0
                remaining -= boundaryDistance
                direction = -direction
            }
        }
        if (measuring) {
            absoluteDistance += distance
            endOffset = logicalOffset
        }
        scrollView.scrollTo(0, (logicalOffset * density).roundToInt())
        scrollView.textView.invalidate()
    }

    private fun measureAccessibilityPair(nowNs: Long) {
        val firstStart = System.nanoTime().coerceAtLeast(nowNs)
        when (recorder.reserveAccessibilityPair(firstStart)) {
            KumiNativeProfileSampleResult.OUTSIDE_MEASUREMENT -> return
            KumiNativeProfileSampleResult.TERMINAL -> {
                fail(KumiNativeProfileFailureStage.SAMPLE_OVERFLOW, "accessibility sample buffer overflowed")
                return
            }
            KumiNativeProfileSampleResult.ACCEPTED -> Unit
        }
        try {
            val before = recorder.accessibilityExtractionAttemptCount
            val firstItems = accessibilityItemCountProvider.itemCount()
            val firstEnd = System.nanoTime()
            val afterFirst = recorder.accessibilityExtractionAttemptCount
            val cachedStart = System.nanoTime()
            val cachedItems = accessibilityItemCountProvider.itemCount()
            val cachedEnd = System.nanoTime()
            val afterCached = recorder.accessibilityExtractionAttemptCount
            if (firstItems != cachedItems ||
                recorder.commitAccessibilityPair(
                    startNs = firstStart,
                    firstDurationNs = firstEnd - firstStart,
                    cachedDurationNs = cachedEnd - cachedStart,
                    itemCount = firstItems.toLong(),
                    firstExtractionDelta = afterFirst - before,
                    cachedExtractionDelta = afterCached - afterFirst,
                ) != KumiNativeProfileSampleResult.ACCEPTED
            ) {
                fail(
                    if (recorder.accessibilitySampleOverflowCount > 0) {
                        KumiNativeProfileFailureStage.SAMPLE_OVERFLOW
                    } else {
                        KumiNativeProfileFailureStage.ACCESSIBILITY_QUERY
                    },
                    "accessibility query pair could not be committed atomically",
                )
            }
        } catch (error: Throwable) {
            fail(
                KumiNativeProfileFailureStage.ACCESSIBILITY_QUERY,
                error.message ?: error.javaClass.simpleName,
            )
        }
    }

    internal fun reportLayoutFailure(error: Throwable) {
        reportFailure(KumiNativeProfileFailureStage.LAYOUT, error.message ?: error.javaClass.simpleName)
    }

    internal fun expireLayoutDeadlineForInstrumentation() {
        layoutDeadlineNs = 0L
    }

    private fun reportFailure(stage: KumiNativeProfileFailureStage, message: String) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            fail(stage, message)
        } else {
            scrollView.post { fail(stage, message) }
        }
    }

    private fun completeMeasurement() {
        afterMeasurementBytes = KumiNativeProfileEnvironment.currentPssBytes()
        finalCounters = counters()
        check(recorder.beginWriting())
        terminal = true
        teardown(clearTerminal = false)
        scrollView.post { writeResult(null) }
    }

    private fun fail(stage: KumiNativeProfileFailureStage, message: String) {
        if (terminal) return
        afterMeasurementBytes = runCatching { KumiNativeProfileEnvironment.currentPssBytes() }.getOrNull()
        finalCounters = counters()
        terminal = true
        teardown(clearTerminal = false)
        scrollView.post { writeResult(KumiNativeProfileError(stage, message)) }
    }

    private fun writeResult(initialError: KumiNativeProfileError?) {
        val result = try {
            makeResult(initialError)
        } catch (error: Throwable) {
            emitTerminalMarker(
                initialError?.stage ?: KumiNativeProfileFailureStage.JSON_ENCODE,
                null,
                error,
            )
            return
        }
        val encoded = try {
            KumiNativeProfileJSON.encodeValidated(result)
        } catch (error: Throwable) {
            emitTerminalMarker(
                initialError?.stage ?: KumiNativeProfileFailureStage.JSON_ENCODE,
                null,
                error,
            )
            return
        }
        val output = try {
            KumiNativeProfileOutput.writeAtomically(activity, encoded)
        } catch (error: Throwable) {
            emitTerminalMarker(KumiNativeProfileFailureStage.OUTPUT_WRITE, null, error)
            return
        }
        if (recorder.state == KumiNativeProfileRecorderState.WRITING) recorder.finish()
        Log.i(
            "KumiNativeProfile",
            KumiNativeProfileOutput.marker(
                runId = launch.runId,
                profile = launch.profile.wireValue,
                status = result.status.wireValue,
                errorStage = result.error?.stage?.wireValue,
                path = output.name,
            ),
        )
    }

    private fun emitTerminalMarker(
        stage: KumiNativeProfileFailureStage,
        path: String?,
        error: Throwable,
    ) {
        Log.e("KumiNativeProfile", "profile ${stage.wireValue} failure", error)
        Log.i(
            "KumiNativeProfile",
            KumiNativeProfileOutput.marker(
                runId = launch.runId,
                profile = launch.profile.wireValue,
                status = KumiNativeProfileStatus.FAILED.wireValue,
                errorStage = stage.wireValue,
                path = path,
            ),
        )
    }

    private fun makeResult(initialError: KumiNativeProfileError?): KumiNativeProfileResult {
        val configuration = launch.configuration
        val displayModes = recorder.displayModeId.values()
        val displayRates = recorder.displayModeRefreshRateHz.values()
        val activeRate = displayRates.firstOrNull() ?: activeMode().refreshRate.toDouble()
        val modeChanges = displayModes.indices.drop(1).count { index ->
            displayModes[index] != displayModes[index - 1] || displayRates[index] != displayRates[index - 1]
        }.toLong()
        val cadence = if (displayModes.isEmpty()) {
            KumiNativeProfileCadenceEstimate(null, null, null, null)
        } else {
            KumiNativeProfileStatistics.androidCadence(
                warmupCallbackIntervalNs = recorder.warmupCallbackIntervalNs.values().toLongArray(),
                measurementCallbackIntervalNs = recorder.callbackIntervalNs.values().toLongArray(),
                displayModeId = displayModes.toLongArray(),
                displayModeRefreshRateHz = displayRates.toDoubleArray(),
                activeDisplayModeRefreshRateHz = activeRate,
            )
        }
        val counterDelta = counterDelta()
        val invariantValues = KumiNativeProfileInvariants.evaluate(
            profile = launch.profile,
            measureDurationNs = configuration.measureDurationNs,
            callbackCount = recorder.callbackStartOffsetNs.count,
            drawStartOffsetNs = recorder.drawStartOffsetNs.values(),
            queryPairStartOffsetNs = recorder.accessibility.startOffsetNs.values(),
            itemCount = recorder.accessibility.itemCount.values(),
            firstExtractionDelta = recorder.accessibility.firstExtractionDelta.values(),
            cachedExtractionDelta = recorder.accessibility.cachedExtractionDelta.values(),
            coreRelayoutAttemptDelta = counterDelta.relayout,
            hostShaperInvocationDelta = counterDelta.shaper,
            accessibilityExtractionAttemptDelta = counterDelta.extraction,
            visibleBufferResizeDelta = counterDelta.bufferResize,
            absoluteDistanceLogicalPx = absoluteDistance,
        )
        val reported = KumiNativeProfileReportedInvariants(
            invariantValues.noCoreRelayoutDuringMeasurement,
            invariantValues.noHostShapingDuringMeasurement,
            invariantValues.noAccessibilityExtractionInScrollProfile,
            invariantValues.noVisibleBufferGrowthAfterWarmup,
            invariantValues.displayAndDrawSamplesPresent,
            invariantValues.drawPresentInEveryQuarter,
            invariantValues.drawToCallbackRatioAtLeastHalf,
            invariantValues.scrollDistancePositive,
            invariantValues.accessibilityPairsPresentInEveryQuarter,
            invariantValues.firstQueriesExtractOneNonEmptyTree,
            invariantValues.cachedQueriesReuseExtraction,
        )
        val falseNames = falseInvariantNames(reported)
        val resultError = initialError ?: falseNames.takeIf { it.isNotEmpty() }?.let {
            KumiNativeProfileError(KumiNativeProfileFailureStage.WORKLOAD_INTEGRITY, it.joinToString(","))
        }
        val isEmulator = KumiNativeProfileEnvironment.isEmulator(Build.FINGERPRINT, Build.MODEL, Build.PRODUCT)
        val lowPower = (activity.getSystemService(Context.POWER_SERVICE) as PowerManager).isPowerSaveMode
        val stableMode = modeChanges == 0L && displayModes.isNotEmpty() && displayRates.all { it == activeRate }
        val requestedPreferred = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) 120.0 else null
        val cadenceEligible = stableMode && activeRate >= 115.0 &&
            (requestedPreferred == null || requestedPreferred >= 115.0)
        val cleanTree = buildMetadata.gitTreeState == "clean"
        val eligible = !isEmulator && !lowPower && cleanTree && stableMode && cadenceEligible
        val before = beforeWarmupBytes
        val after = afterMeasurementBytes
        val hasFootprintPair = before != null && after != null
        return KumiNativeProfileJSON.createValidated(
            runId = launch.runId,
            status = if (resultError == null) KumiNativeProfileStatus.PASSED else KumiNativeProfileStatus.FAILED,
            error = resultError,
            platform = KumiNativeProfilePlatform(
                KumiNativeProfilePlatformName.ANDROID,
                Build.VERSION.RELEASE,
                Build.MODEL,
                isEmulator,
            ),
            profile = launch.profile,
            fixture = KumiNativeProfileFixture("long-xhtml-horizontal", 64, buildMetadata.fixtureSha256),
            build = KumiNativeProfileBuild(
                buildMetadata.gitRevision,
                buildMetadata.gitTreeState,
                BuildConfig.VERSION_NAME,
                BuildConfig.FLAVOR + BuildConfig.BUILD_TYPE.replaceFirstChar { it.uppercaseChar() },
                KumiNativeRenderer().abiVersion(),
                buildMetadata.harnessVersion,
            ),
            configuration = KumiNativeProfileConfigurationObservation(
                configuration.warmupDurationNs,
                configuration.measureDurationNs,
                configuration.scrollSpeedLogicalPxPerSecond,
                configuration.accessibilityCadenceNs,
                configuration.sampleCapacity,
            ),
            environment = KumiNativeProfileEnvironmentObservation(thermalState(), lowPower, "unknown"),
            display = KumiNativeProfileDisplay(
                maximumRefreshRateHz = maximumRefreshRate(),
                activeDisplayModeRefreshRateHz = activeRate,
                observedEffectiveRefreshRateHz = cadence.observedEffectiveRefreshRateHz,
                requestedFrameRateRangeHz = KumiNativeProfileRequestedFrameRateRangeHz(
                    requestedPreferred,
                    requestedPreferred,
                    requestedPreferred,
                ),
                cadenceSource = "display_mode",
                nominalPeriodNs = cadence.nominalPeriodNs,
                callbackStartOffsetNs = recorder.callbackStartOffsetNs.values(),
                callbackIntervalNs = recorder.callbackIntervalNs.values(),
                scheduledPeriodNs = emptyList(),
                displayModeId = displayModes,
                displayModeRefreshRateHz = displayRates,
                displayModeChangeCount = modeChanges,
                sampleOverflowCount = recorder.displaySampleOverflowCount.toLong(),
                summaryMs = recorder.displaySummaryMilliseconds(),
                estimatedMissedPeriods = cadence.estimatedMissedPeriods,
                missedEstimateUnavailableReason = cadence.unavailableReason?.wireValue,
            ),
            scroll = KumiNativeProfileScroll(
                viewportWidthLogicalPx = scrollView.width / density,
                viewportHeightLogicalPx = scrollView.height / density,
                contentHeightLogicalPx = scrollView.textView.contentHeight / density,
                startOffsetLogicalPx = startOffset,
                endOffsetLogicalPx = endOffset,
                absoluteDistanceLogicalPx = absoluteDistance,
                drawStartOffsetNs = recorder.drawStartOffsetNs.values(),
                drawDurationNs = recorder.drawDurationNs.values(),
                drawSampleOverflowCount = recorder.drawSampleOverflowCount.toLong(),
                drawSummaryMs = recorder.drawSummaryMilliseconds(),
                visibleLookupStartOffsetNs = recorder.visibleLookupStartOffsetNs.values(),
                visibleLookupDurationNs = recorder.visibleLookupDurationNs.values(),
                visibleLookupSampleOverflowCount = recorder.visibleLookupSampleOverflowCount.toLong(),
                visibleLookupSummaryMs = recorder.visibleLookupSummaryMilliseconds(),
                drawCountByQuarter = KumiNativeProfileQuarterCounter.counts(
                    recorder.drawStartOffsetNs.values(),
                    configuration.measureDurationNs,
                ).map(Int::toLong),
            ),
            accessibility = KumiNativeProfileAccessibility(
                queryPairCount = recorder.accessibility.count,
                queryPairStartOffsetNs = recorder.accessibility.startOffsetNs.values(),
                firstQueryDurationNs = recorder.accessibility.firstDurationNs.values(),
                cachedQueryDurationNs = recorder.accessibility.cachedDurationNs.values(),
                itemCount = recorder.accessibility.itemCount.values(),
                firstQueryExtractionDelta = recorder.accessibility.firstExtractionDelta.values(),
                cachedQueryExtractionDelta = recorder.accessibility.cachedExtractionDelta.values(),
                sampleOverflowCount = recorder.accessibilitySampleOverflowCount.toLong(),
                firstQuerySummaryMs = recorder.firstAccessibilitySummaryMilliseconds(),
                cachedQuerySummaryMs = recorder.cachedAccessibilitySummaryMilliseconds(),
                extractionAttemptDelta = counterDelta.extraction,
            ),
            footprint = KumiNativeProfileFootprint(
                if (hasFootprintPair) "pss" else "unavailable",
                before.takeIf { hasFootprintPair },
                after.takeIf { hasFootprintPair },
                if (hasFootprintPair) checkNotNull(after) - checkNotNull(before) else null,
            ),
            counters = KumiNativeProfileCounters(
                counterDelta.relayout,
                counterDelta.shaper,
                counterDelta.bufferResize,
                counterDelta.verticalBuild,
                counterDelta.imageDraw,
            ),
            invariants = reported,
            baselineEligibility = KumiNativeProfileBaselineEligibility(
                physicalDevice = !isEmulator,
                lowPowerModeDisabled = !lowPower,
                cleanGitTree = cleanTree,
                displayModeStable = stableMode,
                requestedOrScheduledCadenceAtLeast115Hz = cadenceEligible,
                eligibleFor120HzBaseline = eligible,
            ),
            measurementNotes = listOf(
                "System.nanoTime and CLOCK_MONOTONIC share Android's boot-relative monotonic time domain",
                "callback intervals are not panel presentation timestamps",
                "probe overhead is not subtracted",
            ),
        )
    }

    private fun counters(): Counters = Counters(
        recorder.coreRelayoutAttemptCount,
        recorder.hostShaperInvocationCount,
        KumiNativeProfileClock.nativeVisibleBufferResizeCount(),
        scrollView.textView.verticalLayoutBuildCount.toLong(),
        recorder.imageDrawCount,
        recorder.accessibilityExtractionAttemptCount,
    )

    private fun counterDelta(): Counters {
        val before = measurementCounters ?: Counters(0, 0, 0, 0, 0, 0)
        val after = finalCounters ?: counters()
        return Counters(
            after.relayout - before.relayout,
            after.shaper - before.shaper,
            after.bufferResize - before.bufferResize,
            after.verticalBuild - before.verticalBuild,
            after.imageDraw - before.imageDraw,
            after.extraction - before.extraction,
        )
    }

    @Suppress("DEPRECATION")
    private fun activeMode(): Display.Mode =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            activity.display?.mode ?: activity.windowManager.defaultDisplay.mode
        } else {
            activity.windowManager.defaultDisplay.mode
        }

    @Suppress("DEPRECATION")
    private fun maximumRefreshRate(): Double =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            val display = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                activity.display ?: activity.windowManager.defaultDisplay
            } else {
                activity.windowManager.defaultDisplay
            }
            display.supportedModes.maxOf { it.refreshRate }.toDouble()
        } else {
            activeMode().refreshRate.toDouble()
        }

    private fun thermalState(): String = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        when ((activity.getSystemService(Context.POWER_SERVICE) as PowerManager).currentThermalStatus) {
            PowerManager.THERMAL_STATUS_NONE -> "nominal"
            PowerManager.THERMAL_STATUS_LIGHT -> "fair"
            PowerManager.THERMAL_STATUS_MODERATE -> "serious"
            else -> "critical"
        }
    } else {
        "unknown"
    }

    private fun falseInvariantNames(value: KumiNativeProfileReportedInvariants): List<String> = listOfNotNull(
        "noCoreRelayoutDuringMeasurement".takeIf { value.noCoreRelayoutDuringMeasurement == false },
        "noHostShapingDuringMeasurement".takeIf { value.noHostShapingDuringMeasurement == false },
        "noAccessibilityExtractionInScrollProfile".takeIf { value.noAccessibilityExtractionInScrollProfile == false },
        "noVisibleBufferGrowthAfterWarmup".takeIf { value.noVisibleBufferGrowthAfterWarmup == false },
        "displayAndDrawSamplesPresent".takeIf { value.displayAndDrawSamplesPresent == false },
        "drawPresentInEveryQuarter".takeIf { value.drawPresentInEveryQuarter == false },
        "drawToCallbackRatioAtLeastHalf".takeIf { value.drawToCallbackRatioAtLeastHalf == false },
        "scrollDistancePositive".takeIf { value.scrollDistancePositive == false },
        "accessibilityPairsPresentInEveryQuarter".takeIf { value.accessibilityPairsPresentInEveryQuarter == false },
        "firstQueriesExtractOneNonEmptyTree".takeIf { value.firstQueriesExtractOneNonEmptyTree == false },
        "cachedQueriesReuseExtraction".takeIf { value.cachedQueriesReuseExtraction == false },
    )

    private fun teardown(clearTerminal: Boolean = true) {
        choreographer.removeFrameCallback(this)
        if (KumiNativeProfileRecorder.current === recorder) KumiNativeProfileRecorder.current = null
        if (KumiNativeProfileFailureChannel.listener === failureListener) {
            KumiNativeProfileFailureChannel.listener = null
        }
        restoreFrameRate()
        if (clearTerminal) terminal = true
    }

    private fun restoreFrameRate() {
        if (frameRateRestored) return
        frameRateRestored = true
        if (Build.VERSION.SDK_INT >= 35) {
            previousRequestedFrameRate?.let(scrollView::setRequestedFrameRate)
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            previousPreferredRefreshRate?.let { previous ->
                val attributes = activity.window.attributes
                attributes.preferredRefreshRate = previous
                activity.window.attributes = attributes
            }
        }
    }
}
