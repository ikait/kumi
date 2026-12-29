package dev.pine.sample

import android.app.Activity
import android.content.Context
import android.os.Build
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import android.view.Choreographer
import android.view.Display
import kotlin.math.roundToInt

fun interface PineNativeProfileAccessibilityCountProvider {
    fun itemCount(): Int
}

class PineNativeProfileController(
    val activity: Activity,
    private val scrollView: PineNativeScrollView,
    private val launch: PineNativeProfileLaunchConfiguration,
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

    private val recorder = PineNativeProfileRecorder(
        PineNativeProfileBufferCapacities(launch.configuration.sampleCapacity),
    )
    private val choreographer = Choreographer.getInstance()
    private val buildMetadata = PineNativeProfileMetadata.current()
    private val failureListener = PineNativeProfileFailureListener { stage, message ->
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
    internal var accessibilityItemCountProvider = PineNativeProfileAccessibilityCountProvider {
        scrollView.textView.nativeAccessibilityItems.size
    }

    fun start() {
        if (started || terminal) return
        started = true
        PineNativeProfileRecorder.current = recorder
        PineNativeProfileFailureChannel.listener = failureListener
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
                PineNativeProfileFailureStage.LIFECYCLE_INTERRUPTED,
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
                PineNativeProfileRecorderState.WAITING_FOR_LAYOUT -> {
                    if (layoutIsReady()) {
                        beginWarmup(nowNs)
                    } else if (nowNs >= layoutDeadlineNs) {
                        fail(PineNativeProfileFailureStage.LAYOUT, "layout did not become scrollable before deadline")
                        return
                    }
                }
                PineNativeProfileRecorderState.WARMING_UP -> {
                    if (!recordWarmup(nowNs)) return
                    advanceScroll(nowNs, measuring = false)
                    if (nowNs - warmupStartNs >= launch.configuration.warmupDurationNs) {
                        beginMeasurement(nowNs)
                    }
                }
                PineNativeProfileRecorderState.MEASURING -> {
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
                        fail(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, "display sample buffer overflowed")
                        return
                    }
                    previousMeasurementCallbackNs = nowNs
                    advanceScroll(nowNs, measuring = true)
                    if (launch.profile == PineNativeProfileKind.ACCESSIBILITY &&
                        elapsedNs >= nextAccessibilityQueryNs
                    ) {
                        measureAccessibilityPair(nowNs)
                        nextAccessibilityQueryNs = Math.addExact(
                            nextAccessibilityQueryNs,
                            launch.configuration.accessibilityCadenceNs,
                        )
                    }
                }
                PineNativeProfileRecorderState.WRITING -> return
                PineNativeProfileRecorderState.TERMINAL -> {
                    fail(
                        if (recorder.hasSampleOverflow) {
                            PineNativeProfileFailureStage.SAMPLE_OVERFLOW
                        } else {
                            PineNativeProfileFailureStage.DRAW
                        },
                        "profile recorder terminated before controller completion",
                    )
                    return
                }
            }
            if (!terminal) choreographer.postFrameCallback(this)
        } catch (error: Throwable) {
            fail(PineNativeProfileFailureStage.DRAW, error.message ?: error.javaClass.simpleName)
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
        beforeWarmupBytes = PineNativeProfileEnvironment.currentPssBytes()
        advanceScroll(nowNs, measuring = false)
    }

    private fun recordWarmup(nowNs: Long): Boolean {
        val interval = nowNs - previousWarmupCallbackNs
        if (interval > 0 && !recorder.recordWarmupCallbackInterval(interval)) {
            fail(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, "warm-up callback buffer overflowed")
            return false
        }
        previousWarmupCallbackNs = nowNs
        return true
    }

    internal fun overflowWarmupCallbacksForInstrumentation() {
        check(recorder.state == PineNativeProfileRecorderState.WARMING_UP)
        var nowNs = previousWarmupCallbackNs
        repeat(launch.configuration.sampleCapacity + 1) {
            nowNs = Math.addExact(nowNs, 1L)
            if (!recordWarmup(nowNs)) return
        }
    }

    internal fun overflowDisplaySamplesForInstrumentation() {
        check(recorder.state == PineNativeProfileRecorderState.MEASURING)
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
                fail(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, "display sample buffer overflowed")
                return
            }
            previousMeasurementCallbackNs = nowNs
        }
    }

    internal fun overflowAccessibilitySamplesForInstrumentation() {
        check(launch.profile == PineNativeProfileKind.ACCESSIBILITY)
        check(recorder.state == PineNativeProfileRecorderState.MEASURING)
        var nowNs = System.nanoTime().coerceAtLeast(recorder.measurementStartNs)
        while (!terminal) {
            nowNs = Math.addExact(nowNs, 1L)
            when (recorder.recordAccessibilityPair(nowNs, 2L, 1L, 3L, 1L, 0L)) {
                PineNativeProfileSampleResult.ACCEPTED -> Unit
                PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT -> error("instrumentation sample left measurement window")
                PineNativeProfileSampleResult.TERMINAL -> {
                    fail(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, "accessibility sample buffer overflowed")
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
            PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT -> return
            PineNativeProfileSampleResult.TERMINAL -> {
                fail(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, "accessibility sample buffer overflowed")
                return
            }
            PineNativeProfileSampleResult.ACCEPTED -> Unit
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
                ) != PineNativeProfileSampleResult.ACCEPTED
            ) {
                fail(
                    if (recorder.accessibilitySampleOverflowCount > 0) {
                        PineNativeProfileFailureStage.SAMPLE_OVERFLOW
                    } else {
                        PineNativeProfileFailureStage.ACCESSIBILITY_QUERY
                    },
                    "accessibility query pair could not be committed atomically",
                )
            }
        } catch (error: Throwable) {
            fail(
                PineNativeProfileFailureStage.ACCESSIBILITY_QUERY,
                error.message ?: error.javaClass.simpleName,
            )
        }
    }

    internal fun reportLayoutFailure(error: Throwable) {
        reportFailure(PineNativeProfileFailureStage.LAYOUT, error.message ?: error.javaClass.simpleName)
    }

    internal fun expireLayoutDeadlineForInstrumentation() {
        layoutDeadlineNs = 0L
    }

    private fun reportFailure(stage: PineNativeProfileFailureStage, message: String) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            fail(stage, message)
        } else {
            scrollView.post { fail(stage, message) }
        }
    }

    private fun completeMeasurement() {
        afterMeasurementBytes = PineNativeProfileEnvironment.currentPssBytes()
        finalCounters = counters()
        check(recorder.beginWriting())
        terminal = true
        teardown(clearTerminal = false)
        scrollView.post { writeResult(null) }
    }

    private fun fail(stage: PineNativeProfileFailureStage, message: String) {
        if (terminal) return
        afterMeasurementBytes = runCatching { PineNativeProfileEnvironment.currentPssBytes() }.getOrNull()
        finalCounters = counters()
        terminal = true
        teardown(clearTerminal = false)
        scrollView.post { writeResult(PineNativeProfileError(stage, message)) }
    }

    private fun writeResult(initialError: PineNativeProfileError?) {
        val result = try {
            makeResult(initialError)
        } catch (error: Throwable) {
            emitTerminalMarker(
                initialError?.stage ?: PineNativeProfileFailureStage.JSON_ENCODE,
                null,
                error,
            )
            return
        }
        val encoded = try {
            PineNativeProfileJSON.encodeValidated(result)
        } catch (error: Throwable) {
            emitTerminalMarker(
                initialError?.stage ?: PineNativeProfileFailureStage.JSON_ENCODE,
                null,
                error,
            )
            return
        }
        val output = try {
            PineNativeProfileOutput.writeAtomically(activity, encoded)
        } catch (error: Throwable) {
            emitTerminalMarker(PineNativeProfileFailureStage.OUTPUT_WRITE, null, error)
            return
        }
        if (recorder.state == PineNativeProfileRecorderState.WRITING) recorder.finish()
        Log.i(
            "PineNativeProfile",
            PineNativeProfileOutput.marker(
                runId = launch.runId,
                profile = launch.profile.wireValue,
                status = result.status.wireValue,
                errorStage = result.error?.stage?.wireValue,
                path = output.name,
            ),
        )
    }

    private fun emitTerminalMarker(
        stage: PineNativeProfileFailureStage,
        path: String?,
        error: Throwable,
    ) {
        Log.e("PineNativeProfile", "profile ${stage.wireValue} failure", error)
        Log.i(
            "PineNativeProfile",
            PineNativeProfileOutput.marker(
                runId = launch.runId,
                profile = launch.profile.wireValue,
                status = PineNativeProfileStatus.FAILED.wireValue,
                errorStage = stage.wireValue,
                path = path,
            ),
        )
    }

    private fun makeResult(initialError: PineNativeProfileError?): PineNativeProfileResult {
        val configuration = launch.configuration
        val displayModes = recorder.displayModeId.values()
        val displayRates = recorder.displayModeRefreshRateHz.values()
        val activeRate = displayRates.firstOrNull() ?: activeMode().refreshRate.toDouble()
        val modeChanges = displayModes.indices.drop(1).count { index ->
            displayModes[index] != displayModes[index - 1] || displayRates[index] != displayRates[index - 1]
        }.toLong()
        val cadence = if (displayModes.isEmpty()) {
            PineNativeProfileCadenceEstimate(null, null, null, null)
        } else {
            PineNativeProfileStatistics.androidCadence(
                warmupCallbackIntervalNs = recorder.warmupCallbackIntervalNs.values().toLongArray(),
                measurementCallbackIntervalNs = recorder.callbackIntervalNs.values().toLongArray(),
                displayModeId = displayModes.toLongArray(),
                displayModeRefreshRateHz = displayRates.toDoubleArray(),
                activeDisplayModeRefreshRateHz = activeRate,
            )
        }
        val counterDelta = counterDelta()
        val invariantValues = PineNativeProfileInvariants.evaluate(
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
        val reported = PineNativeProfileReportedInvariants(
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
            PineNativeProfileError(PineNativeProfileFailureStage.WORKLOAD_INTEGRITY, it.joinToString(","))
        }
        val isEmulator = PineNativeProfileEnvironment.isEmulator(Build.FINGERPRINT, Build.MODEL, Build.PRODUCT)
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
        return PineNativeProfileJSON.createValidated(
            runId = launch.runId,
            status = if (resultError == null) PineNativeProfileStatus.PASSED else PineNativeProfileStatus.FAILED,
            error = resultError,
            platform = PineNativeProfilePlatform(
                PineNativeProfilePlatformName.ANDROID,
                Build.VERSION.RELEASE,
                Build.MODEL,
                isEmulator,
            ),
            profile = launch.profile,
            fixture = PineNativeProfileFixture("long-xhtml-horizontal", 64, buildMetadata.fixtureSha256),
            build = PineNativeProfileBuild(
                buildMetadata.gitRevision,
                buildMetadata.gitTreeState,
                BuildConfig.VERSION_NAME,
                BuildConfig.FLAVOR + BuildConfig.BUILD_TYPE.replaceFirstChar { it.uppercaseChar() },
                PineNativeRendererSample().abiVersion(),
                buildMetadata.harnessVersion,
            ),
            configuration = PineNativeProfileConfigurationObservation(
                configuration.warmupDurationNs,
                configuration.measureDurationNs,
                configuration.scrollSpeedLogicalPxPerSecond,
                configuration.accessibilityCadenceNs,
                configuration.sampleCapacity,
            ),
            environment = PineNativeProfileEnvironmentObservation(thermalState(), lowPower, "unknown"),
            display = PineNativeProfileDisplay(
                maximumRefreshRateHz = maximumRefreshRate(),
                activeDisplayModeRefreshRateHz = activeRate,
                observedEffectiveRefreshRateHz = cadence.observedEffectiveRefreshRateHz,
                requestedFrameRateRangeHz = PineNativeProfileRequestedFrameRateRangeHz(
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
            scroll = PineNativeProfileScroll(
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
                drawCountByQuarter = PineNativeProfileQuarterCounter.counts(
                    recorder.drawStartOffsetNs.values(),
                    configuration.measureDurationNs,
                ).map(Int::toLong),
            ),
            accessibility = PineNativeProfileAccessibility(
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
            footprint = PineNativeProfileFootprint(
                if (hasFootprintPair) "pss" else "unavailable",
                before.takeIf { hasFootprintPair },
                after.takeIf { hasFootprintPair },
                if (hasFootprintPair) checkNotNull(after) - checkNotNull(before) else null,
            ),
            counters = PineNativeProfileCounters(
                counterDelta.relayout,
                counterDelta.shaper,
                counterDelta.bufferResize,
                counterDelta.verticalBuild,
                counterDelta.imageDraw,
            ),
            invariants = reported,
            baselineEligibility = PineNativeProfileBaselineEligibility(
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
        PineNativeProfileClock.nativeVisibleBufferResizeCount(),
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

    private fun falseInvariantNames(value: PineNativeProfileReportedInvariants): List<String> = listOfNotNull(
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
        if (PineNativeProfileRecorder.current === recorder) PineNativeProfileRecorder.current = null
        if (PineNativeProfileFailureChannel.listener === failureListener) {
            PineNativeProfileFailureChannel.listener = null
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
