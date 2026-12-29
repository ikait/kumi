package dev.pine.sample

import android.content.Intent
import android.util.Log
import android.os.Build
import android.os.SystemClock
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PineNativeProfileTest {
    private companion object {
        const val PERIOD_AT_LONG_UPPER_BOUND_RATE_HZ = 1.0842021724855044e-10
        const val PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ = 5.421010862427522e-11
    }

    @Test
    fun statisticsUseNearestRankAndExactMissedPeriodRounding() {
        val summary = PineNativeProfileStatistics.summaryMilliseconds(
            longArrayOf(1_000_000, 5_000_000, 2_000_000, 4_000_000, 3_000_000),
        )!!
        assertEquals(3.0, summary.p50, 0.0)
        assertEquals(5.0, summary.p95, 0.0)
        assertEquals(5.0, summary.p99, 0.0)
        assertEquals(5.0, summary.max, 0.0)
        assertEquals(0, PineNativeProfileStatistics.missedPeriods(14, 10))
        assertEquals(1, PineNativeProfileStatistics.missedPeriods(15, 10))
        assertEquals(2, PineNativeProfileStatistics.missedPeriods(25, 10))
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileStatistics.missedPeriods(10, 0)
        }
    }

    @Test
    fun androidCadenceRequiresStableModeAndWarmupAgreement() {
        val stable = PineNativeProfileStatistics.androidCadence(
            warmupCallbackIntervalNs = longArrayOf(8_333_333, 8_400_000, 8_300_000),
            measurementCallbackIntervalNs = longArrayOf(8_333_333, 16_666_666),
            displayModeId = longArrayOf(7, 7, 7),
            displayModeRefreshRateHz = doubleArrayOf(120.0, 120.0, 120.0),
            activeDisplayModeRefreshRateHz = 120.0,
        )
        assertEquals(8_333_333L, stable.nominalPeriodNs)
        assertEquals(1L, stable.estimatedMissedPeriods)
        assertNull(stable.unavailableReason)

        val mismatch = PineNativeProfileStatistics.androidCadence(
            warmupCallbackIntervalNs = longArrayOf(16_666_667, 16_666_667),
            measurementCallbackIntervalNs = longArrayOf(8_333_333),
            displayModeId = longArrayOf(7, 7),
            displayModeRefreshRateHz = doubleArrayOf(120.0, 120.0),
            activeDisplayModeRefreshRateHz = 120.0,
        )
        assertNull(mismatch.estimatedMissedPeriods)
        assertEquals(PineNativeProfileMissedEstimateUnavailableReason.CADENCE_MISMATCH, mismatch.unavailableReason)

        val changed = PineNativeProfileStatistics.androidCadence(
            warmupCallbackIntervalNs = longArrayOf(8_333_333, 8_333_333),
            measurementCallbackIntervalNs = longArrayOf(8_333_333),
            displayModeId = longArrayOf(7, 8),
            displayModeRefreshRateHz = doubleArrayOf(120.0, 60.0),
            activeDisplayModeRefreshRateHz = 120.0,
        )
        assertEquals(PineNativeProfileMissedEstimateUnavailableReason.MODE_CHANGED, changed.unavailableReason)

        val roundedSixtyHertz = PineNativeProfileStatistics.androidCadence(
            warmupCallbackIntervalNs = longArrayOf(16_666_667, 16_666_667),
            measurementCallbackIntervalNs = longArrayOf(16_666_667),
            displayModeId = longArrayOf(9, 9),
            displayModeRefreshRateHz = doubleArrayOf(60.0, 60.0),
            activeDisplayModeRefreshRateHz = 60.0,
        )
        assertEquals(16_666_667L, roundedSixtyHertz.nominalPeriodNs)
    }

    @Test
    fun androidCadenceRejectsPeriodsOutsideKotlinIntegerRangeWithoutSaturation() {
        val largestRepresentablePeriod = Math.nextDown(9_223_372_036_854_775_808.0)
        val acceptedRate = 1_000_000_000.0 / largestRepresentablePeriod
        val accepted = PineNativeProfileStatistics.androidCadence(
            warmupCallbackIntervalNs = longArrayOf(),
            measurementCallbackIntervalNs = longArrayOf(),
            displayModeId = longArrayOf(1),
            displayModeRefreshRateHz = doubleArrayOf(acceptedRate),
            activeDisplayModeRefreshRateHz = acceptedRate,
        )
        assertEquals(largestRepresentablePeriod.toLong(), accepted.nominalPeriodNs)

        for (refreshRateHz in listOf(
            PERIOD_AT_LONG_UPPER_BOUND_RATE_HZ,
            PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ,
            Double.MIN_VALUE,
        )) {
            assertThrows(IllegalArgumentException::class.java) {
                PineNativeProfileStatistics.androidCadence(
                    warmupCallbackIntervalNs = longArrayOf(8_333_333),
                    measurementCallbackIntervalNs = longArrayOf(8_333_333),
                    displayModeId = longArrayOf(1, 1),
                    displayModeRefreshRateHz = doubleArrayOf(refreshRateHz, refreshRateHz),
                    activeDisplayModeRefreshRateHz = refreshRateHz,
                )
            }
        }
    }

    @Test
    fun encoderRejectsCadencePeriodsThatWouldSaturateToLongMaxValue() {
        val mutations: List<Pair<String, (JSONObject) -> Unit>> = listOf(
            "period at 2^63 nanoseconds" to {
                it.setSaturatingAndroidCadence(PERIOD_AT_LONG_UPPER_BOUND_RATE_HZ)
            },
            "period at 2^64 nanoseconds" to {
                it.setSaturatingAndroidCadence(PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ)
            },
        )
        assertEncodedMutationsRejected(androidResult().toString(), mutations)
    }

    @Test
    fun encoderRejectsOutOfRangeActiveCadenceBeforeModeChangeOutcome() {
        assertEncodedMutationsRejected(
            androidResult().toString(),
            listOf("out-of-range active cadence with mode change" to {
                it.getJSONObject("display").apply {
                    put("activeDisplayModeRefreshRateHz", PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ)
                    put("displayModeId", JSONArray(listOf(1, 2)))
                    put(
                        "displayModeRefreshRateHz",
                        JSONArray(
                            listOf(
                                PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ,
                                PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ,
                            ),
                        ),
                    )
                    put("displayModeChangeCount", 1)
                    put("nominalPeriodNs", JSONObject.NULL)
                    put("estimatedMissedPeriods", JSONObject.NULL)
                    put("missedEstimateUnavailableReason", "mode_changed")
                }
                it.getJSONObject("baselineEligibility").apply {
                    put("displayModeStable", false)
                    put("requestedOrScheduledCadenceAtLeast115Hz", false)
                    put("eligibleFor120HzBaseline", false)
                }
            }),
        )
    }

    @Test
    fun androidCadenceRejectsOutOfRangeActiveRateBeforeModeChangeOutcome() {
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileStatistics.androidCadence(
                warmupCallbackIntervalNs = longArrayOf(8_333_333),
                measurementCallbackIntervalNs = longArrayOf(8_333_333),
                displayModeId = longArrayOf(1, 2),
                displayModeRefreshRateHz = doubleArrayOf(
                    PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ,
                    PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ,
                ),
                activeDisplayModeRefreshRateHz = PERIOD_AT_UINT64_UPPER_BOUND_RATE_HZ,
            )
        }
    }

    @Test
    fun capacityAndAccessibilityPairsAreBoundedAndAtomic() {
        assertEquals(
            2_944,
            PineNativeProfileConfiguration.sampleCapacity(
                warmupDurationNs = 2_000_000_000,
                measureDurationNs = 10_000_000_000,
            ),
        )
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileConfiguration.sampleCapacity(20_000_000_000, 11_000_000_000)
        }
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileConfiguration.validated(
                profile = PineNativeProfileKind.ACCESSIBILITY,
                warmupDurationNs = 1,
                measureDurationNs = 1_999_999_999,
                scrollSpeedLogicalPxPerSecond = 600.0,
                accessibilityCadenceNs = 250_000_000,
            )
        }

        val buffer = PineNativeProfileLongBuffer(2)
        assertTrue(buffer.append(1))
        assertTrue(buffer.append(2))
        assertFalse(buffer.append(3))
        assertEquals(listOf(1L, 2L), buffer.values())

        val pairs = PineNativeProfileAccessibilityBuffer(1)
        assertTrue(pairs.append(1, 2, 3, 4, 1, 0))
        assertFalse(pairs.append(5, 6, 7, 8, 1, 0))
        assertEquals(1, pairs.count)
        assertEquals(listOf(1L), pairs.startOffsetNs.values())
        assertEquals(listOf(2L), pairs.firstDurationNs.values())
        assertEquals(listOf(3L), pairs.cachedDurationNs.values())
        assertEquals(listOf(4L), pairs.itemCount.values())
        assertEquals(listOf(1L), pairs.firstExtractionDelta.values())
        assertEquals(listOf(0L), pairs.cachedExtractionDelta.values())
    }

    @Test
    fun failureStagesExposeTheStableMinimumDataContract() {
        assertEquals(
            setOf(PineNativeProfileFailureMinimumData.PLATFORM, PineNativeProfileFailureMinimumData.BUILD),
            PineNativeProfileFailureStage.LAUNCH_CONFIGURATION.minimumData,
        )
        assertTrue(PineNativeProfileFailureStage.LAYOUT.minimumData.contains(PineNativeProfileFailureMinimumData.CONFIGURATION))
        assertTrue(PineNativeProfileFailureStage.SAMPLE_OVERFLOW.minimumData.contains(PineNativeProfileFailureMinimumData.OVERFLOW_COUNT))
        assertTrue(PineNativeProfileFailureStage.DRAW.minimumData.contains(PineNativeProfileFailureMinimumData.COUNTERS))
        assertTrue(PineNativeProfileFailureStage.ACCESSIBILITY_QUERY.minimumData.contains(PineNativeProfileFailureMinimumData.PARTIAL_SAMPLES))
        assertEquals(
            setOf(PineNativeProfileFailureMinimumData.OBSERVED_DATA),
            PineNativeProfileFailureStage.LIFECYCLE_INTERRUPTED.minimumData,
        )
        assertTrue(PineNativeProfileFailureStage.WORKLOAD_INTEGRITY.minimumData.contains(PineNativeProfileFailureMinimumData.INVARIANTS))
        assertEquals(
            setOf(PineNativeProfileFailureMinimumData.COMPLETE_RESULT),
            PineNativeProfileFailureStage.JSON_ENCODE.minimumData,
        )
        assertEquals(
            setOf(PineNativeProfileFailureMinimumData.ENCODED_RESULT),
            PineNativeProfileFailureStage.OUTPUT_WRITE.minimumData,
        )
    }

    @Test
    fun quarterCoverageAndProfileSpecificInvariantsAreExact() {
        assertEquals(listOf(1, 1, 1, 1), PineNativeProfileQuarterCounter.counts(listOf(0, 25, 50, 75), 100))
        assertFalse(PineNativeProfileQuarterCounter.coversEveryQuarter(listOf(0, 25, 50), 100))
        val scroll = PineNativeProfileInvariants.evaluate(
            profile = PineNativeProfileKind.SCROLL,
            measureDurationNs = 100,
            callbackCount = 4,
            drawStartOffsetNs = listOf(0, 25, 50, 75),
            queryPairStartOffsetNs = emptyList(),
            itemCount = emptyList(),
            firstExtractionDelta = emptyList(),
            cachedExtractionDelta = emptyList(),
            coreRelayoutAttemptDelta = 0,
            hostShaperInvocationDelta = 0,
            accessibilityExtractionAttemptDelta = 0,
            visibleBufferResizeDelta = 0,
            absoluteDistanceLogicalPx = 1.0,
        )
        assertEquals(true, scroll.noAccessibilityExtractionInScrollProfile)
        assertNull(scroll.accessibilityPairsPresentInEveryQuarter)

        val accessibility = PineNativeProfileInvariants.evaluate(
            profile = PineNativeProfileKind.ACCESSIBILITY,
            measureDurationNs = 100,
            callbackCount = 4,
            drawStartOffsetNs = listOf(0, 25, 50, 75),
            queryPairStartOffsetNs = listOf(0, 25, 50, 75),
            itemCount = listOf(2, 2, 2, 2),
            firstExtractionDelta = listOf(1, 1, 1, 1),
            cachedExtractionDelta = listOf(0, 0, 0, 0),
            coreRelayoutAttemptDelta = 0,
            hostShaperInvocationDelta = 0,
            accessibilityExtractionAttemptDelta = 4,
            visibleBufferResizeDelta = 0,
            absoluteDistanceLogicalPx = 1.0,
        )
        assertNull(accessibility.noAccessibilityExtractionInScrollProfile)
        assertEquals(true, accessibility.accessibilityPairsPresentInEveryQuarter)
        assertEquals(true, accessibility.firstQueriesExtractOneNonEmptyTree)
        assertEquals(true, accessibility.cachedQueriesReuseExtraction)
    }

    @Test
    fun recorderUsesFixedBuffersAndProbeRecordsOnlyWhileMeasuring() {
        val capacities = PineNativeProfileBufferCapacities(all = 1)
        val recorder = PineNativeProfileRecorder(capacities)
        assertEquals(PineNativeProfileRecorderState.WAITING_FOR_LAYOUT, recorder.state)
        assertTrue(recorder.beginWarmup())
        assertTrue(recorder.beginMeasurement(10))
        PineNativeProfileRecorder.current = recorder
        try {
            assertEquals(7, pineProfileDraw { 7 })
            assertEquals(9, pineProfileVisibleLookup { 9 })
            assertEquals(
                PineNativeProfileSampleResult.ACCEPTED,
                recorder.recordVisibleLookupOffset(5, 1),
            )
        } finally {
            PineNativeProfileRecorder.current = null
        }
        assertEquals(1, recorder.drawDurationNs.count)
        assertEquals(1, recorder.visibleLookupDurationNs.count)
        assertEquals(PineNativeProfileSampleResult.TERMINAL, recorder.recordDraw(20, 1))
        assertEquals(1, recorder.drawSampleOverflowCount)
        assertEquals(PineNativeProfileRecorderState.TERMINAL, recorder.state)
        assertNull(recorder.drawSummaryMilliseconds())
    }

    @Test
    fun recorderFiltersDrawLookupAndAccessibilityStartsOutsideMeasurementWindow() {
        fun recorder() = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(1)).also {
            assertTrue(it.beginWarmup())
            assertTrue(it.beginMeasurement(startNs = 100L, durationNs = 10L))
        }

        val draw = recorder()
        assertEquals(PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT, draw.recordDraw(99L, 1L))
        assertEquals(PineNativeProfileSampleResult.ACCEPTED, draw.recordDraw(109L, 20L))
        assertEquals(PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT, draw.recordDraw(110L, 1L))
        assertEquals(PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT, draw.recordDraw(111L, 1L))
        assertEquals(listOf(9L), draw.drawStartOffsetNs.values())
        assertEquals(listOf(20L), draw.drawDurationNs.values())
        assertEquals(0, draw.drawSampleOverflowCount)
        assertEquals(PineNativeProfileRecorderState.MEASURING, draw.state)

        val lookup = recorder()
        assertEquals(PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT, lookup.recordVisibleLookup(99L, 1L))
        assertEquals(PineNativeProfileSampleResult.ACCEPTED, lookup.recordVisibleLookup(109L, 20L))
        assertEquals(PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT, lookup.recordVisibleLookup(110L, 1L))
        assertEquals(PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT, lookup.recordVisibleLookup(111L, 1L))
        assertEquals(listOf(9L), lookup.visibleLookupStartOffsetNs.values())
        assertEquals(listOf(20L), lookup.visibleLookupDurationNs.values())
        assertEquals(0, lookup.visibleLookupSampleOverflowCount)
        assertEquals(PineNativeProfileRecorderState.MEASURING, lookup.state)

        val accessibility = recorder()
        assertEquals(
            PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT,
            accessibility.recordAccessibilityPair(99L, 1L, 1L, 2L, 1L, 0L),
        )
        assertEquals(
            PineNativeProfileSampleResult.ACCEPTED,
            accessibility.recordAccessibilityPair(109L, 20L, 30L, 2L, 1L, 0L),
        )
        assertEquals(
            PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT,
            accessibility.recordAccessibilityPair(110L, 1L, 1L, 2L, 1L, 0L),
        )
        assertEquals(
            PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT,
            accessibility.recordAccessibilityPair(111L, 1L, 1L, 2L, 1L, 0L),
        )
        assertEquals(listOf(9L), accessibility.accessibility.startOffsetNs.values())
        assertEquals(listOf(20L), accessibility.accessibility.firstDurationNs.values())
        assertEquals(listOf(30L), accessibility.accessibility.cachedDurationNs.values())
        assertEquals(0, accessibility.accessibilitySampleOverflowCount)
        assertEquals(PineNativeProfileRecorderState.MEASURING, accessibility.state)
    }

    @Test
    fun profileProbeAndNativeSinkTreatOutsideMeasurementAsNonFailure() {
        val recorder = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(1))
        assertTrue(recorder.beginWarmup())
        assertTrue(recorder.beginMeasurement(startNs = 0L, durationNs = 1L))
        val failures = mutableListOf<PineNativeProfileFailureStage>()
        PineNativeProfileFailureChannel.listener = PineNativeProfileFailureListener { stage, _ -> failures += stage }
        PineNativeProfileRecorder.current = recorder
        val renderer = PineNativeRendererSample()
        val layout = renderer.layoutXhtml(
            PineNativeRendererSample.longXhtmlFixture(64).toByteArray(),
            320f,
            240f,
        )
        val sink = PineNativeRendererSample.RecordingDrawSink()
        try {
            PineNativeProfileClock.nativePrepareProfileRecorder(layout, recorder)
            pineProfileViewDraw {
                renderer.drawVisible(layout, 0f, 0f, 10_000f, 10_000f, sink)
            }
        } finally {
            renderer.freeLayout(layout)
            PineNativeProfileRecorder.current = null
            PineNativeProfileFailureChannel.listener = null
        }
        assertTrue(sink.events.isNotEmpty())
        assertTrue(failures.isEmpty())
        assertEquals(0, recorder.drawStartOffsetNs.count)
        assertEquals(0, recorder.visibleLookupStartOffsetNs.count)
        assertEquals(0, recorder.drawSampleOverflowCount)
        assertEquals(0, recorder.visibleLookupSampleOverflowCount)
        assertEquals(PineNativeProfileRecorderState.MEASURING, recorder.state)
    }

    @Test
    fun profileViewDrawReportsOverflowAndDrawFailureExactlyOnceWithoutThrowing() {
        val recorder = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(1))
        assertTrue(recorder.beginWarmup())
        assertTrue(recorder.beginMeasurement(System.nanoTime()))
        val failures = mutableListOf<PineNativeProfileFailureStage>()
        PineNativeProfileFailureChannel.listener = PineNativeProfileFailureListener { stage, _ ->
            failures += stage
        }
        PineNativeProfileRecorder.current = recorder
        try {
            pineProfileViewDraw { Unit }
            pineProfileViewDraw { Unit }
        } finally {
            PineNativeProfileRecorder.current = null
            PineNativeProfileFailureChannel.listener = null
        }
        assertEquals(listOf(PineNativeProfileFailureStage.SAMPLE_OVERFLOW), failures)
        assertEquals(1, recorder.drawSampleOverflowCount)

        val drawFailures = mutableListOf<PineNativeProfileFailureStage>()
        PineNativeProfileFailureChannel.listener = PineNativeProfileFailureListener { stage, _ ->
            drawFailures += stage
        }
        try {
            pineProfileViewDraw { error("draw callback failed") }
        } finally {
            PineNativeProfileFailureChannel.listener = null
        }
        assertEquals(listOf(PineNativeProfileFailureStage.DRAW), drawFailures)
        assertThrows(IllegalStateException::class.java) {
            pineProfileViewDraw { error("draw without active profile") }
        }
    }

    @Test
    fun accessibilityCapacityIsReservedBeforeEitherQueryRuns() {
        val recorder = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(1))
        assertTrue(recorder.beginWarmup())
        assertTrue(recorder.beginMeasurement(0))
        assertEquals(PineNativeProfileSampleResult.ACCEPTED, recorder.reserveAccessibilityPair(0))
        assertEquals(
            PineNativeProfileSampleResult.ACCEPTED,
            recorder.commitAccessibilityPair(0, 1, 1, 2, 1, 0),
        )
        var queryCount = 0
        if (recorder.reserveAccessibilityPair(1) == PineNativeProfileSampleResult.ACCEPTED) {
            queryCount += 1
        }
        assertEquals(0, queryCount)
        assertEquals(1, recorder.accessibilitySampleOverflowCount)
        assertEquals(PineNativeProfileRecorderState.TERMINAL, recorder.state)
        assertEquals(1, recorder.accessibility.count)
    }

    @Test
    fun kotlinAndNativeMonotonicClocksShareOneMeasurementDomain() {
        val before = System.nanoTime()
        val native = PineNativeProfileClock.nativeNowNs()
        val after = System.nanoTime()
        assertTrue("native monotonic time preceded Kotlin sample", native >= before)
        assertTrue("native monotonic time followed Kotlin sample", native <= after)
    }

    @Test
    fun profiledJniRecordsEveryVisibleLookupAttempt() {
        val renderer = PineNativeRendererSample()
        val layout = renderer.layoutXhtml(
            PineNativeRendererSample.longXhtmlFixture(64).toByteArray(),
            320f,
            240f,
        )
        try {
            PineNativeProfileClock.nativeSetVisibleBufferCapacityForInstrumentation(layout, 0)
            fun measuredDraw(): PineNativeProfileRecorder {
                val recorder = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(8))
                assertTrue(recorder.beginWarmup())
                assertTrue(recorder.beginMeasurement(System.nanoTime()))
                PineNativeProfileClock.nativePrepareProfileRecorder(layout, recorder)
                PineNativeProfileRecorder.current = recorder
                try {
                    val visibleCount = renderer.drawVisible(
                        layout,
                        0f,
                        0f,
                        10_000f,
                        10_000f,
                        PineNativeRendererSample.RecordingDrawSink(),
                    )
                    assertTrue("fixture produced no visible chunks", visibleCount > 0)
                } finally {
                    PineNativeProfileRecorder.current = null
                }
                return recorder
            }

            val cold = measuredDraw()
            assertEquals(
                "visible buffer resize count=${renderer.visibleBufferResizeCount(layout)}",
                2,
                cold.visibleLookupDurationNs.count,
            )
            assertEquals(1, measuredDraw().visibleLookupDurationNs.count)

            PineNativeProfileClock.nativeSetVisibleBufferCapacityForInstrumentation(layout, 0)
            val recorder = PineNativeProfileRecorder(
                PineNativeProfileBufferCapacities(8).copy(lookupStart = 1, lookupDuration = 1),
            )
            val sink = PineNativeRendererSample.RecordingDrawSink()
            assertTrue(recorder.beginWarmup())
            assertTrue(recorder.beginMeasurement(System.nanoTime()))
            PineNativeProfileClock.nativePrepareProfileRecorder(layout, recorder)
            PineNativeProfileRecorder.current = recorder
            try {
                val failure = assertThrows(IllegalStateException::class.java) {
                    renderer.drawVisible(layout, 0f, 0f, 10_000f, 10_000f, sink)
                }
                assertEquals("pine profile visible lookup sink failed", failure.message)
            } finally {
                PineNativeProfileRecorder.current = null
            }
            assertEquals(1, recorder.visibleLookupDurationNs.count)
            assertEquals(1, recorder.visibleLookupSampleOverflowCount)
            assertTrue("payload callbacks ran after profile sink failure", sink.events.isEmpty())
        } finally {
            renderer.freeLayout(layout)
        }
    }

    @Test
    fun profiledJniCachesRecorderLookupBeforeDrawAndRejectsWrongClass() {
        val renderer = PineNativeRendererSample()
        val layout = renderer.layoutXhtml(
            PineNativeRendererSample.longXhtmlFixture(64).toByteArray(),
            320f,
            240f,
        )
        val recorder = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(8))
        assertTrue(recorder.beginWarmup())
        assertTrue(recorder.beginMeasurement(System.nanoTime()))
        try {
            assertThrows(IllegalArgumentException::class.java) {
                PineNativeProfileClock.nativePrepareProfileRecorder(layout, Any())
            }
            val before = PineNativeProfileClock.nativeProfileRecorderLookupCountForInstrumentation()
            PineNativeProfileClock.nativePrepareProfileRecorder(layout, recorder)
            val afterPrepare = PineNativeProfileClock.nativeProfileRecorderLookupCountForInstrumentation()
            assertTrue(afterPrepare > before)
            PineNativeProfileRecorder.current = recorder
            try {
                repeat(2) {
                    renderer.drawVisible(
                        layout,
                        0f,
                        0f,
                        10_000f,
                        10_000f,
                        PineNativeRendererSample.RecordingDrawSink(),
                    )
                }
            } finally {
                PineNativeProfileRecorder.current = null
            }
            assertEquals(
                afterPrepare,
                PineNativeProfileClock.nativeProfileRecorderLookupCountForInstrumentation(),
            )
            assertThrows(IllegalArgumentException::class.java) {
                PineNativeProfileClock.nativePrepareProfileRecorder(layout, Any())
            }
        } finally {
            renderer.freeLayout(layout)
        }
    }

    @Test
    fun everyPrimitiveRecorderBufferCanOverflowIndependently() {
        fun recorder(capacities: PineNativeProfileBufferCapacities) =
            PineNativeProfileRecorder(capacities).also {
                assertTrue(it.beginWarmup())
                assertTrue(it.beginMeasurement(0))
            }

        fun assertDisplayOverflow(capacities: PineNativeProfileBufferCapacities, record: (PineNativeProfileRecorder) -> Unit) {
            val value = recorder(capacities)
            record(value)
            assertEquals(1, value.displaySampleOverflowCount)
            assertEquals(null, value.displaySummaryMilliseconds())
            assertEquals(PineNativeProfileRecorderState.TERMINAL, value.state)
        }

        val three = PineNativeProfileBufferCapacities(all = 3)
        assertDisplayOverflow(three.copy(callbackStart = 1)) { value ->
            assertTrue(value.recordAndroidCallback(0, 0, false, 7, 120.0))
            assertFalse(value.recordAndroidCallback(1, 1, true, 7, 120.0))
        }
        assertDisplayOverflow(three.copy(callbackInterval = 1)) { value ->
            assertTrue(value.recordAndroidCallback(0, 0, false, 7, 120.0))
            assertTrue(value.recordAndroidCallback(1, 1, true, 7, 120.0))
            assertFalse(value.recordAndroidCallback(2, 1, true, 7, 120.0))
        }

        PineNativeProfileRecorder(three.copy(callbackInterval = 1)).also { value ->
            assertTrue(value.beginWarmup())
            assertTrue(value.recordWarmupCallbackInterval(10))
            assertFalse(value.recordWarmupCallbackInterval(10))
            assertEquals(1, value.displaySampleOverflowCount)
            assertEquals(PineNativeProfileRecorderState.TERMINAL, value.state)
            assertEquals(listOf(10L), value.warmupCallbackIntervalNs.values())
        }
        assertDisplayOverflow(three.copy(scheduledPeriod = 1)) { value ->
            assertTrue(value.recordIosCallback(0, null, 8))
            assertFalse(value.recordIosCallback(1, 1, 8))
        }
        assertDisplayOverflow(three.copy(displayModeId = 1)) { value ->
            assertTrue(value.recordAndroidCallback(0, 0, false, 7, 120.0))
            assertFalse(value.recordAndroidCallback(1, 1, true, 7, 120.0))
        }
        assertDisplayOverflow(three.copy(displayModeRefreshRate = 1)) { value ->
            assertTrue(value.recordAndroidCallback(0, 0, false, 7, 120.0))
            assertFalse(value.recordAndroidCallback(1, 1, true, 7, 120.0))
        }

        for (capacities in listOf(three.copy(drawStart = 1), three.copy(drawDuration = 1))) {
            val value = recorder(capacities)
            assertEquals(PineNativeProfileSampleResult.ACCEPTED, value.recordDraw(0, 1))
            assertEquals(PineNativeProfileSampleResult.TERMINAL, value.recordDraw(1, 1))
            assertEquals(1, value.drawSampleOverflowCount)
        }
        for (capacities in listOf(three.copy(lookupStart = 1), three.copy(lookupDuration = 1))) {
            val value = recorder(capacities)
            assertEquals(PineNativeProfileSampleResult.ACCEPTED, value.recordVisibleLookup(0, 1))
            assertEquals(PineNativeProfileSampleResult.TERMINAL, value.recordVisibleLookup(1, 1))
            assertEquals(1, value.visibleLookupSampleOverflowCount)
        }

        val accessibilityCapacities = listOf(
            three.copy(accessibilityStart = 1),
            three.copy(accessibilityFirstDuration = 1),
            three.copy(accessibilityCachedDuration = 1),
            three.copy(accessibilityItemCount = 1),
            three.copy(accessibilityFirstExtractionDelta = 1),
            three.copy(accessibilityCachedExtractionDelta = 1),
        )
        for (capacities in accessibilityCapacities) {
            val value = recorder(capacities)
            assertEquals(
                PineNativeProfileSampleResult.ACCEPTED,
                value.recordAccessibilityPair(0, 1, 1, 2, 1, 0),
            )
            assertEquals(
                PineNativeProfileSampleResult.TERMINAL,
                value.recordAccessibilityPair(1, 1, 1, 2, 1, 0),
            )
            assertEquals(1, value.accessibilitySampleOverflowCount)
            assertEquals(1, value.accessibility.count)
            assertEquals(null, value.firstAccessibilitySummaryMilliseconds())
            assertEquals(null, value.cachedAccessibilitySummaryMilliseconds())
        }
    }

    @Test
    fun canonicalFixturesDecodeAndSemanticMutationsFail() {
        val passing = assetText("passing-scroll.json")
        val failed = assetText("failed-layout.json")
        val passingResult = PineNativeProfileJSON.decodeAndValidate(passing)
        val failedResult = PineNativeProfileJSON.decodeAndValidate(failed)
        assertEquals("long-xhtml-horizontal", passingResult.fixture.name)
        assertEquals(2_944, passingResult.configuration.sampleCapacity)
        assertEquals("nominal", passingResult.environment.thermalState)
        assertEquals(4, passingResult.scroll.drawCountByQuarter.size)
        assertEquals(0, passingResult.accessibility.queryPairCount)
        assertEquals(0L, passingResult.counters.coreRelayoutAttemptDelta)
        assertEquals(true, passingResult.invariants.displayAndDrawSamplesPresent)
        assertTrue(passingResult.measurementNotes.isNotEmpty())
        assertEquals(PineNativeProfileFailureStage.LAYOUT, failedResult.error?.stage)
        assertNull(failedResult.display.cadenceSource)
        assertNull(failedResult.scroll.viewportWidthLogicalPx)
        assertNull(failedResult.accessibility.queryPairCount)

        val missing = JSONObject(passing).apply { remove("platform") }.toString()
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileJSON.decodeAndValidate(missing)
        }
        val extra = JSONObject(passing).apply { put("unexpected", true) }.toString()
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileJSON.decodeAndValidate(extra)
        }
        val wrongCardinality = JSONObject(passing).apply {
            getJSONObject("scroll").put("drawDurationNs", JSONArray())
        }.toString()
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileJSON.decodeAndValidate(wrongCardinality)
        }
        val wrongInvariants = JSONObject(passing).apply {
            getJSONObject("invariants").put("accessibilityPairsPresentInEveryQuarter", true)
        }.toString()
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileJSON.decodeAndValidate(wrongInvariants)
        }
        for (stage in listOf(
            PineNativeProfileFailureStage.SAMPLE_OVERFLOW,
            PineNativeProfileFailureStage.DRAW,
            PineNativeProfileFailureStage.ACCESSIBILITY_QUERY,
            PineNativeProfileFailureStage.WORKLOAD_INTEGRITY,
            PineNativeProfileFailureStage.JSON_ENCODE,
            PineNativeProfileFailureStage.OUTPUT_WRITE,
        )) {
            val insufficient = JSONObject(failed).apply {
                getJSONObject("error").put("stage", stage.wireValue)
            }.toString()
            assertThrows(stage.wireValue, IllegalArgumentException::class.java) {
                PineNativeProfileJSON.decodeAndValidate(insufficient)
            }
        }
    }

    @Test
    fun warmupDisplayOverflowWithoutMeasurementSamplesIsContractValid() {
        val result = JSONObject(assetText("failed-layout.json")).apply {
            getJSONObject("error").apply {
                put("stage", PineNativeProfileFailureStage.SAMPLE_OVERFLOW.wireValue)
                put("message", "warm-up callback buffer overflowed")
            }
            getJSONObject("scroll").apply {
                put("viewportWidthLogicalPx", 390.0)
                put("viewportHeightLogicalPx", 844.0)
                put("contentHeightLogicalPx", 5_000.0)
                put("startOffsetLogicalPx", 0.0)
                put("endOffsetLogicalPx", 0.0)
                put("absoluteDistanceLogicalPx", 0.0)
            }
            getJSONObject("display").put("sampleOverflowCount", 1)
        }
        assertEquals(
            PineNativeProfileFailureStage.SAMPLE_OVERFLOW,
            PineNativeProfileJSON.decodeAndValidate(result.toString()).error?.stage,
        )
    }

    @Test
    fun encoderRejectsSharedProvenanceConfigurationAndSchemaMutations() {
        assertEquals(
            "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4",
            assetText("fixture.sha256").trim(),
        )
        val mutations: List<Pair<String, (JSONObject) -> Unit>> = listOf(
            "non-UUID runId" to { it.put("runId", "not-a-uuid") },
            "non-v1 UUID runId" to { it.put("runId", "00000000-0000-0000-0000-000000000000") },
            "short git revision" to { it.getJSONObject("build").put("gitRevision", "abc") },
            "wrong harness version" to { it.getJSONObject("build").put("profileHarnessVersion", 2) },
            "wrong ABI" to { it.getJSONObject("build").put("ffiAbiVersion", PineNativeRendererSample.EXPECTED_ABI_VERSION - 1) },
            "wrong canonical fixture digest" to {
                it.getJSONObject("fixture").put("utf8Sha256", "0".repeat(64))
            },
            "wrong canonical repetitions" to { it.getJSONObject("fixture").put("repetitions", 63) },
            "wrong deterministic capacity" to { it.getJSONObject("configuration").put("sampleCapacity", 2_945) },
            "capacity outside bounded integer range" to {
                it.getJSONObject("configuration").put("sampleCapacity", 4_294_970_240L)
            },
            "Double 2^63 footprint integers" to {
                it.getJSONObject("footprint").apply {
                    put("beforeWarmupBytes", 9_223_372_036_854_776_000.0)
                    put("afterMeasurementBytes", 9_223_372_036_854_776_000.0)
                    put("deltaBytes", 0)
                }
            },
            "negative overflow" to { it.getJSONObject("scroll").put("drawSampleOverflowCount", -1) },
            "null footprint metric" to { it.getJSONObject("footprint").put("metric", JSONObject.NULL) },
            "empty platform version" to { it.getJSONObject("platform").put("osVersion", "") },
            "query count outside bounded array cardinality" to {
                it.getJSONObject("accessibility").put("queryPairCount", 4_294_967_296L)
            },
            "overlong measurement notes" to {
                it.put("measurementNotes", JSONArray(List(8_193) { "note" }))
            },
        )
        assertEncodedMutationsRejected(assetText("passing-scroll.json"), mutations)
    }

    @Test
    fun integerParserRejectsDoubleValuesOutsideSignedLongRangeWithoutSaturation() {
        val lowerBound = -9_223_372_036_854_776_000.0
        assertEquals(
            Long.MIN_VALUE,
            PineNativeProfileSemanticValidator.exactLong(lowerBound, "lowerBound"),
        )
        assertEquals(
            Math.nextUp(lowerBound).toLong(),
            PineNativeProfileSemanticValidator.exactLong(Math.nextUp(lowerBound), "insideLowerBound"),
        )
        for (invalid in listOf(
            Math.nextDown(lowerBound),
            9_223_372_036_854_776_000.0,
            1.5,
            Double.POSITIVE_INFINITY,
        )) {
            assertThrows(IllegalArgumentException::class.java) {
                PineNativeProfileSemanticValidator.exactLong(invalid, "invalid")
            }
        }
    }

    @Test
    fun emulatorDetectionRecognizesAvdBuildIdentifiers() {
        assertTrue(PineNativeProfileEnvironment.isEmulator("generic/sdk", "Pixel", "phone"))
        assertTrue(PineNativeProfileEnvironment.isEmulator("release", "Android Emulator", "phone"))
        assertTrue(PineNativeProfileEnvironment.isEmulator("release", "sdk_gphone64_arm64", "phone"))
        assertTrue(PineNativeProfileEnvironment.isEmulator("release", "Pixel", "sdk_gphone64_arm64"))
        assertFalse(PineNativeProfileEnvironment.isEmulator("google/panther", "Pixel 7", "panther"))
    }

    @Test
    fun encoderRecomputesDerivedMetricsFromRawObservations() {
        val mutations: List<Pair<String, (JSONObject) -> Unit>> = listOf(
            "display summary" to {
                it.getJSONObject("display").getJSONObject("summaryMs").put("p50", 8.334)
            },
            "draw summary" to {
                it.getJSONObject("scroll").getJSONObject("drawSummaryMs").put("p95", 2.001)
            },
            "iOS nominal cadence" to {
                it.getJSONObject("display").put("nominalPeriodNs", 8_333_334)
            },
            "iOS missed periods" to {
                it.getJSONObject("display").put("estimatedMissedPeriods", 1)
            },
            "draw quarter counts" to {
                it.getJSONObject("scroll").put("drawCountByQuarter", JSONArray(listOf(4, 0, 0, 0)))
            },
            "relayout invariant" to {
                it.getJSONObject("counters").put("coreRelayoutAttemptDelta", 1)
            },
            "scroll extraction invariant" to {
                it.getJSONObject("accessibility").put("extractionAttemptDelta", 1)
            },
            "display sample invariant" to {
                it.getJSONObject("display").apply {
                    put("callbackStartOffsetNs", JSONArray())
                    put("callbackIntervalNs", JSONArray())
                    put("scheduledPeriodNs", JSONArray())
                    put("summaryMs", JSONObject.NULL)
                    put("nominalPeriodNs", JSONObject.NULL)
                    put("estimatedMissedPeriods", 0)
                }
            },
            "scroll distance invariant" to {
                it.getJSONObject("scroll").put("absoluteDistanceLogicalPx", 0.0)
            },
            "clean-tree eligibility" to {
                it.getJSONObject("build").put("gitTreeState", "dirty")
            },
            "display stability eligibility" to {
                it.getJSONObject("display").put("displayModeChangeCount", 1)
            },
            "footprint delta" to {
                it.getJSONObject("footprint").put("afterMeasurementBytes", 13_000_001)
            },
        )
        assertEncodedMutationsRejected(assetText("passing-scroll.json"), mutations)
    }

    @Test
    fun encoderRecomputesAccessibilityInvariantsFromQuerySamples() {
        val source = JSONObject(assetText("passing-scroll.json")).apply {
            put("profile", "accessibility")
            getJSONObject("accessibility").apply {
                put("queryPairCount", 4)
                put("queryPairStartOffsetNs", JSONArray(listOf(1_000, 2_500_001_000, 5_000_001_000, 7_500_001_000)))
                put("firstQueryDurationNs", JSONArray(listOf(1_000_000, 1_000_000, 1_000_000, 1_000_000)))
                put("cachedQueryDurationNs", JSONArray(listOf(100_000, 100_000, 100_000, 100_000)))
                put("itemCount", JSONArray(listOf(2, 2, 2, 2)))
                put("firstQueryExtractionDelta", JSONArray(listOf(1, 1, 1, 1)))
                put("cachedQueryExtractionDelta", JSONArray(listOf(0, 0, 0, 0)))
                put("firstQuerySummaryMs", JSONObject(mapOf("p50" to 1.0, "p95" to 1.0, "p99" to 1.0, "max" to 1.0)))
                put("cachedQuerySummaryMs", JSONObject(mapOf("p50" to 0.1, "p95" to 0.1, "p99" to 0.1, "max" to 0.1)))
                put("extractionAttemptDelta", 4)
            }
            getJSONObject("invariants").apply {
                put("noAccessibilityExtractionInScrollProfile", JSONObject.NULL)
                put("accessibilityPairsPresentInEveryQuarter", true)
                put("firstQueriesExtractOneNonEmptyTree", true)
                put("cachedQueriesReuseExtraction", true)
            }
        }.toString()
        PineNativeProfileJSON.decodeAndValidate(source)
        val mutations: List<Pair<String, (JSONObject) -> Unit>> = listOf(
            "query quarter coverage" to {
                it.getJSONObject("accessibility").put("queryPairStartOffsetNs", JSONArray(listOf(1, 2, 3, 4)))
            },
            "empty first-query tree" to {
                it.getJSONObject("accessibility").getJSONArray("itemCount").put(0, 0)
            },
            "first-query extraction" to {
                it.getJSONObject("accessibility").getJSONArray("firstQueryExtractionDelta").put(1, 0)
            },
            "cached-query extraction" to {
                it.getJSONObject("accessibility").getJSONArray("cachedQueryExtractionDelta").put(3, 1)
            },
        )
        assertEncodedMutationsRejected(source, mutations)
    }

    @Test
    fun launchAndPostLaunchFailureStagesEnforceSharedMinimumData() {
        val launch = JSONObject(assetText("failed-layout.json")).apply {
            getJSONObject("error").apply {
                put("stage", "launch_configuration")
                put("message", "invalid launch arguments")
            }
            put("profile", JSONObject.NULL)
            put("fixture", JSONObject(mapOf(
                "name" to JSONObject.NULL,
                "repetitions" to JSONObject.NULL,
                "utf8Sha256" to JSONObject.NULL,
            )))
            put("configuration", JSONObject(mapOf(
                "warmupDurationNs" to JSONObject.NULL,
                "measureDurationNs" to JSONObject.NULL,
                "scrollSpeedLogicalPxPerSecond" to JSONObject.NULL,
                "accessibilityCadenceNs" to JSONObject.NULL,
                "sampleCapacity" to JSONObject.NULL,
            )))
        }
        val launchResult = PineNativeProfileJSON.decodeAndValidate(launch.toString())
        assertNull(launchResult.profile)
        assertNull(launchResult.fixture.name)
        assertNull(launchResult.configuration.measureDurationNs)

        val postLaunchMutations: List<Pair<String, (JSONObject) -> Unit>> = listOf(
            "layout without parsed configuration" to {
                it.getJSONObject("configuration").put("measureDurationNs", JSONObject.NULL)
            },
            "layout without parsed fixture" to {
                it.getJSONObject("fixture").put("utf8Sha256", JSONObject.NULL)
            },
            "layout without parsed profile" to {
                it.put("profile", JSONObject.NULL)
            },
            "lifecycle without parsed configuration" to {
                it.getJSONObject("error").put("stage", "lifecycle_interrupted")
                it.getJSONObject("configuration").put("sampleCapacity", JSONObject.NULL)
            },
        )
        assertEncodedMutationsRejected(assetText("failed-layout.json"), postLaunchMutations)
    }

    @Test
    fun completionAndWorkloadFailureStagesRequireSharedCompleteData() {
        val completeFailure = JSONObject(assetText("passing-scroll.json")).apply {
            put("status", "failed")
            put("error", JSONObject(mapOf("stage" to "output_write", "message" to "output failed")))
        }.toString()
        PineNativeProfileJSON.decodeAndValidate(completeFailure)

        val completionMutations: List<Pair<String, (JSONObject) -> Unit>> = listOf(
            "completion environment" to {
                it.getJSONObject("environment").put("lowPowerMode", JSONObject.NULL)
            },
            "completion display metadata" to {
                it.getJSONObject("display").put("maximumRefreshRateHz", JSONObject.NULL)
            },
            "completion accessibility count" to {
                it.getJSONObject("accessibility").put("queryPairCount", JSONObject.NULL)
            },
            "completion eligibility" to {
                it.getJSONObject("baselineEligibility").apply {
                    put("displayModeStable", JSONObject.NULL)
                    put("eligibleFor120HzBaseline", JSONObject.NULL)
                }
            },
            "completion invariant" to {
                it.getJSONObject("invariants").put("noCoreRelayoutDuringMeasurement", JSONObject.NULL)
            },
        )
        assertEncodedMutationsRejected(completeFailure, completionMutations)

        assertEncodedMutationsRejected(
            assetText("passing-scroll.json"),
            listOf("workload message omits false invariant" to {
                it.put("status", "failed")
                it.put("error", JSONObject(mapOf("stage" to "workload_integrity", "message" to "wrong message")))
                it.getJSONObject("scroll").put("absoluteDistanceLogicalPx", 0.0)
                it.getJSONObject("invariants").put("scrollDistancePositive", false)
            }),
        )

        assertEncodedMutationsRejected(
            assetText("passing-scroll.json"),
            listOf("passed result lacks environment" to {
                it.getJSONObject("environment").put("thermalState", JSONObject.NULL)
            }),
        )
    }

    @Test
    fun sharedValidCadenceAndCompleteEmptyWorkloadShapesAreAccepted() {
        val zeroIntervalAndroid = androidResult().apply {
            getJSONObject("display").apply {
                put("callbackIntervalNs", JSONArray(listOf(0)))
                put("summaryMs", JSONObject(mapOf("p50" to 0.0, "p95" to 0.0, "p99" to 0.0, "max" to 0.0)))
                put("estimatedMissedPeriods", 0)
            }
        }
        PineNativeProfileJSON.decodeAndValidate(zeroIntervalAndroid.toString())

        val mismatchAndroid = androidResult().apply {
            getJSONObject("display").apply {
                put("observedEffectiveRefreshRateHz", 60.0)
                put("estimatedMissedPeriods", JSONObject.NULL)
                put("missedEstimateUnavailableReason", "cadence_mismatch")
            }
        }
        PineNativeProfileJSON.decodeAndValidate(mismatchAndroid.toString())

        val modeChangeAndroid = androidResult().apply {
            getJSONObject("display").apply {
                put("nominalPeriodNs", JSONObject.NULL)
                put("displayModeId", JSONArray(listOf(1, 2)))
                put("displayModeRefreshRateHz", JSONArray(listOf(120.0, 60.0)))
                put("displayModeChangeCount", 1)
                put("estimatedMissedPeriods", JSONObject.NULL)
                put("missedEstimateUnavailableReason", "mode_changed")
            }
            getJSONObject("baselineEligibility").apply {
                put("displayModeStable", false)
                put("requestedOrScheduledCadenceAtLeast115Hz", false)
                put("eligibleFor120HzBaseline", false)
            }
        }
        PineNativeProfileJSON.decodeAndValidate(modeChangeAndroid.toString())

        val emptyWorkload = JSONObject(assetText("passing-scroll.json")).apply {
            put("status", "failed")
            put(
                "error",
                JSONObject(mapOf(
                    "stage" to "workload_integrity",
                    "message" to "displayAndDrawSamplesPresent drawPresentInEveryQuarter drawToCallbackRatioAtLeastHalf",
                )),
            )
            getJSONObject("scroll").apply {
                put("drawStartOffsetNs", JSONArray())
                put("drawDurationNs", JSONArray())
                put("drawSummaryMs", JSONObject.NULL)
                put("visibleLookupStartOffsetNs", JSONArray())
                put("visibleLookupDurationNs", JSONArray())
                put("visibleLookupSummaryMs", JSONObject.NULL)
                put("drawCountByQuarter", JSONArray(listOf(0, 0, 0, 0)))
            }
            getJSONObject("invariants").apply {
                put("displayAndDrawSamplesPresent", false)
                put("drawPresentInEveryQuarter", false)
                put("drawToCallbackRatioAtLeastHalf", false)
            }
        }
        val result = PineNativeProfileJSON.decodeAndValidate(emptyWorkload.toString())
        PineNativeProfileJSON.encodeValidated(result)
    }

    @Test
    fun profileEncoderWritesValidatorReadyAndroidOutputAtomically() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val expectedRunId = InstrumentationRegistry.getArguments().getString("pineExpectedRunId")
        val result = withValidProfileMetadata {
            currentRunResult(expectedRunId ?: UUID.randomUUID().toString())
        }
        assertEquals(BuildConfig.VERSION_NAME, result.build.appVersion)
        assertEquals(currentBuildConfiguration(), result.build.buildConfiguration)
        assertEquals(
            result.build.gitTreeState == "clean",
            result.baselineEligibility.cleanGitTree,
        )
        File(context.filesDir, "pine-profile-result.json").delete()
        val encoded = PineNativeProfileJSON.encodeValidated(result)
        val output = PineNativeProfileOutput.writeAtomically(context.filesDir, encoded)
        val marker = PineNativeProfileOutput.marker(
            runId = result.runId,
            profile = result.profile!!.wireValue,
            status = result.status.wireValue,
            errorStage = null,
            path = output.name,
        )
        assertEquals("pine-profile-result.json", output.name)
        assertFalse(File(context.filesDir, "${output.name}.tmp").exists())
        assertTrue(marker.startsWith("PINE_PROFILE_RESULT runId=${result.runId} profile=scroll status=passed errorStage=none path="))
        assertTrue(
            PineNativeProfileOutput.marker("a b", "scroll", "failed", "draw", "dir/a.json")
                .contains("runId=a%20b profile=scroll status=failed errorStage=draw path=dir%2Fa.json"),
        )
        Log.i("PineNativeProfile", marker)
    }

    @Test
    fun atomicWriterPreservesTargetAndCleansTemporaryFilesOnWriteAndReplaceFailure() {
        val directory = File(
            InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            "native-profile-writer-${UUID.randomUUID()}",
        ).apply { assertTrue(mkdirs()) }
        val target = File(directory, "result.json").apply { writeText("original") }

        val writeFailure = PineNativeProfileAtomicWriter.Operations(
            createDirectories = { true },
            writeAndSync = { _, _ -> throw IOException("write failed") },
            replace = { _, _ -> throw AssertionError("replace must not run after write failure") },
            delete = { it.delete() },
        )
        assertThrows(IOException::class.java) {
            PineNativeProfileAtomicWriter.writeAtomically(
                directory, target.name, "new".toByteArray(), writeFailure,
            )
        }
        assertEquals("original", target.readText())
        assertTrue(directory.listFiles()!!.none { it.name.endsWith(".tmp") })

        val replaceFailure = PineNativeProfileAtomicWriter.Operations(
            createDirectories = { true },
            writeAndSync = { file, bytes -> file.writeBytes(bytes) },
            replace = { _, _ -> throw IOException("replace failed") },
            delete = { it.delete() },
        )
        assertThrows(IOException::class.java) {
            PineNativeProfileAtomicWriter.writeAtomically(
                directory, target.name, "new".toByteArray(), replaceFailure,
            )
        }
        assertEquals("original", target.readText())
        assertTrue(directory.listFiles()!!.none { it.name.endsWith(".tmp") })
        directory.deleteRecursively()
    }

    @Test
    fun activityProfilesProduceExactMeasuredWorkloads() {
        val scroll = runActivityProfile(PineNativeProfileKind.SCROLL)
        assertEquals("${scroll.error}", PineNativeProfileStatus.PASSED, scroll.status)
        assertEquals(scroll.scroll.drawStartOffsetNs.size, scroll.scroll.drawDurationNs.size)
        assertEquals(
            scroll.scroll.drawStartOffsetNs.size,
            scroll.scroll.visibleLookupStartOffsetNs.size,
        )
        assertEquals(
            scroll.scroll.visibleLookupStartOffsetNs.size,
            scroll.scroll.visibleLookupDurationNs.size,
        )
        assertTrue(scroll.scroll.drawStartOffsetNs.isNotEmpty())
        assertTrue(scroll.scroll.drawCountByQuarter.all { it > 0 })
        assertTrue((scroll.scroll.absoluteDistanceLogicalPx ?: 0.0) > 0.0)
        assertEquals(0L, scroll.counters.coreRelayoutAttemptDelta)
        assertEquals(0L, scroll.counters.hostShaperInvocationDelta)
        assertEquals(0L, scroll.counters.visibleBufferResizeDelta)
        assertEquals(0L, scroll.counters.verticalLayoutBuildDelta)
        assertEquals(0L, scroll.accessibility.extractionAttemptDelta)
        assertEquals(true, scroll.invariants.noAccessibilityExtractionInScrollProfile)
        assertDisplayModeSamplesAreAtomic(scroll)

        val accessibility = runActivityProfile(PineNativeProfileKind.ACCESSIBILITY)
        assertEquals("${accessibility.error}", PineNativeProfileStatus.PASSED, accessibility.status)
        val pairCount = accessibility.accessibility.queryPairCount ?: 0
        assertTrue(pairCount >= 8)
        assertEquals(pairCount, accessibility.accessibility.queryPairStartOffsetNs.size)
        assertEquals(pairCount, accessibility.accessibility.firstQueryDurationNs.size)
        assertEquals(pairCount, accessibility.accessibility.cachedQueryDurationNs.size)
        assertEquals(pairCount, accessibility.accessibility.itemCount.size)
        assertEquals(pairCount, accessibility.accessibility.firstQueryExtractionDelta.size)
        assertEquals(pairCount, accessibility.accessibility.cachedQueryExtractionDelta.size)
        assertTrue(accessibility.accessibility.itemCount.all { it > 0 })
        assertTrue(accessibility.accessibility.firstQueryExtractionDelta.all { it == 1L })
        assertTrue(accessibility.accessibility.cachedQueryExtractionDelta.all { it == 0L })
        assertEquals(true, accessibility.invariants.accessibilityPairsPresentInEveryQuarter)
        assertDisplayModeSamplesAreAtomic(accessibility)
    }

    @Test
    fun controllerInterruptBeforeFirstFrameWritesOneLifecycleResultAndMarker() {
        assertLifecycleInterruption(afterReadyFrame = false)
    }

    @Test
    fun controllerInterruptWhileRunningWritesOneLifecycleResultAndMarker() {
        assertLifecycleInterruption(afterReadyFrame = true)
    }

    @Test
    fun controllerLayoutDeadlineWritesOneLayoutFailureAndRestoresFrameRate() {
        withValidProfileMetadata {
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            val context = instrumentation.targetContext
            val output = File(context.filesDir, "pine-profile-result.json")
            assertTrue(output.delete() || !output.exists())
            val runId = UUID.randomUUID().toString()
            val intent = Intent(context, PineNativeDemoActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                putExtra(PineNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
            }
            ActivityScenario.launch<PineNativeDemoActivity>(intent).use { scenario ->
                scenario.onActivity { activity ->
                    val originalRate = activity.scrollView.requestedFrameRate
                    val controller = PineNativeProfileController(
                        activity,
                        activity.scrollView,
                        testLaunch(runId, PineNativeProfileKind.SCROLL),
                    )
                    controller.start()
                    assertEquals(120f, activity.scrollView.requestedFrameRate, 0f)
                    controller.expireLayoutDeadlineForInstrumentation()
                    controller.doFrame(System.nanoTime())
                    controller.interrupt()
                    assertEquals(originalRate, activity.scrollView.requestedFrameRate, 0f)
                }
                waitForFile(output)
                val result = PineNativeProfileJSON.decodeAndValidate(output.readText())
                assertEquals(PineNativeProfileFailureStage.LAYOUT, result.error?.stage)
            }
        }
    }

    @Test
    fun controllerDrawOverflowAndDrawExceptionWriteSchemaValidTerminalResults() {
        val overflow = runControllerFailure(PineNativeProfileKind.SCROLL) { controller ->
            val recorder = requireNotNull(PineNativeProfileRecorder.current)
            repeat(controllerSampleCapacity(PineNativeProfileKind.SCROLL) + 1) {
                pineProfileViewDraw { Unit }
            }
            assertEquals(1, recorder.drawSampleOverflowCount)
        }
        assertEquals(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, overflow.error?.stage)
        assertEquals(1L, overflow.scroll.drawSampleOverflowCount)

        val draw = runControllerFailure(PineNativeProfileKind.SCROLL) {
            pineProfileViewDraw { error("injected view draw failure") }
        }
        assertEquals(PineNativeProfileFailureStage.DRAW, draw.error?.stage)
        assertEquals("injected view draw failure", draw.error?.message)

        val nativeOverflow = runControllerFailure(PineNativeProfileKind.SCROLL) {
            val renderer = PineNativeRendererSample()
            val layout = renderer.layoutXhtml(
                PineNativeRendererSample.longXhtmlFixture(64).toByteArray(),
                320f,
                240f,
            )
            val recorder = requireNotNull(PineNativeProfileRecorder.current)
            val sink = PineNativeRendererSample.RecordingDrawSink()
            try {
                PineNativeProfileClock.nativePrepareProfileRecorder(layout, recorder)
                repeat(controllerSampleCapacity(PineNativeProfileKind.SCROLL)) {
                    assertEquals(
                        PineNativeProfileSampleResult.ACCEPTED,
                        recorder.recordVisibleLookup(System.nanoTime(), 0L),
                    )
                }
                PineNativeProfileClock.nativeSetVisibleBufferCapacityForInstrumentation(layout, 0)
                pineProfileViewDraw {
                    renderer.drawVisible(layout, 0f, 0f, 10_000f, 10_000f, sink)
                }
                assertTrue("payload callbacks ran after native profile sink failure", sink.events.isEmpty())
            } finally {
                renderer.freeLayout(layout)
            }
        }
        assertEquals(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, nativeOverflow.error?.stage)
        assertEquals(1L, nativeOverflow.scroll.visibleLookupSampleOverflowCount)
        assertEquals(0L, nativeOverflow.scroll.drawSampleOverflowCount)
    }

    @Test
    fun controllerWarmupOverflowPublishesDisplayOwnerCounter() {
        val result = runControllerWarmupFailure { controller ->
            controller.overflowWarmupCallbacksForInstrumentation()
        }
        assertEquals(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, result.error?.stage)
        assertEquals(1L, result.display.sampleOverflowCount)
        assertTrue(result.display.callbackStartOffsetNs.isEmpty())
    }

    @Test
    fun controllerOwnerOverflowKeepsPartialSamplesAndNullsAffectedSummaries() {
        val display = runControllerFailure(PineNativeProfileKind.SCROLL) { controller ->
            controller.overflowDisplaySamplesForInstrumentation()
        }
        assertEquals(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, display.error?.stage)
        assertEquals(1L, display.display.sampleOverflowCount)
        assertTrue(display.display.callbackIntervalNs.isNotEmpty())
        assertEquals(null, display.display.summaryMs)

        val accessibility = runControllerFailure(PineNativeProfileKind.ACCESSIBILITY) { controller ->
            controller.overflowAccessibilitySamplesForInstrumentation()
        }
        assertEquals(PineNativeProfileFailureStage.SAMPLE_OVERFLOW, accessibility.error?.stage)
        assertEquals(1L, accessibility.accessibility.sampleOverflowCount)
        assertTrue(accessibility.accessibility.firstQueryDurationNs.isNotEmpty())
        assertEquals(null, accessibility.accessibility.firstQuerySummaryMs)
        assertEquals(null, accessibility.accessibility.cachedQuerySummaryMs)
    }

    @Test
    fun controllerAccessibilityExceptionUsesDedicatedStageAfterCapacityReservation() {
        var queryCount = 0
        val result = runControllerFailure(PineNativeProfileKind.ACCESSIBILITY) { controller ->
            controller.accessibilityItemCountProvider = PineNativeProfileAccessibilityCountProvider {
                queryCount += 1
                error("injected accessibility query failure")
            }
            controller.doFrame(System.nanoTime())
        }
        assertEquals(1, queryCount)
        assertEquals(PineNativeProfileFailureStage.ACCESSIBILITY_QUERY, result.error?.stage)
        assertEquals(0, result.accessibility.queryPairCount)
        assertEquals(0L, result.accessibility.sampleOverflowCount)
    }

    @Test
    fun launchOwnedLayoutExceptionWritesOneLayoutResultAndMarker() {
        withValidProfileMetadata {
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            val context = instrumentation.targetContext
            val output = File(context.filesDir, "pine-profile-result.json")
            assertTrue(output.delete() || !output.exists())
            shellOutput("logcat -c")
            val runId = UUID.randomUUID().toString()
            val intent = profileIntent(context, runId, PineNativeProfileKind.SCROLL).apply {
                putExtra(PineNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
            }
            ActivityScenario.launch<PineNativeDemoActivity>(intent).use { scenario ->
                scenario.onActivity { activity ->
                    PineNativeProfileLaunch.start(activity, activity.scrollView)
                    PineNativeProfileLaunch.layout(activity) {
                        error("injected layout failure")
                    }
                }
                waitForFile(output)
                val result = PineNativeProfileJSON.decodeAndValidate(output.readText())
                assertEquals(PineNativeProfileFailureStage.LAYOUT, result.error?.stage)
                assertEquals("injected layout failure", result.error?.message)
                assertSingleMarker(runId, PineNativeProfileKind.SCROLL, result)
            }
        }
    }

    @Test
    fun invalidLaunchEmitsExactFailureMarkerBeforePostedLayout() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val output = File(context.filesDir, "pine-profile-result.json")
        assertTrue(output.delete() || !output.exists())
        shellOutput("logcat -c")
        val runId = UUID.randomUUID().toString()
        val intent = profileIntent(context, runId, PineNativeProfileKind.SCROLL).apply {
            putExtra("dev.pine.sample.PROFILE", "invalid-profile")
        }
        context.startActivity(intent)
        val expected = PineNativeProfileOutput.marker(
            runId,
            "invalid-profile",
            PineNativeProfileStatus.FAILED.wireValue,
            PineNativeProfileFailureStage.LAUNCH_CONFIGURATION.wireValue,
            null,
        )
        val deadline = SystemClock.elapsedRealtime() + 5_000L
        var markers = emptyList<String>()
        while (markers.isEmpty() && SystemClock.elapsedRealtime() < deadline) {
            markers = shellOutput("logcat -d -v raw -s PineNativeProfile:E")
                .lineSequence()
                .filter { it.startsWith("PINE_PROFILE_RESULT runId=$runId ") }
                .toList()
            if (markers.isEmpty()) SystemClock.sleep(25L)
        }
        assertEquals(listOf(expected), markers)
        assertFalse(output.exists())
    }

    @Test
    fun pssIsConvertedFromKibToBytesAndBuildDefaultsAreExplicitlyInvalid() {
        assertEquals(1_024L, PineNativeProfileEnvironment.pssKilobytesToBytes(1))
        assertEquals(0L, PineNativeProfileEnvironment.pssKilobytesToBytes(0))
        assertThrows(IllegalArgumentException::class.java) {
            PineNativeProfileEnvironment.pssKilobytesToBytes(-1)
        }
        val usesDefaults = BuildConfig.pineGitRevision.startsWith("INVALID_")
        if (usesDefaults) {
            assertEquals("INVALID_GIT_REVISION", BuildConfig.pineGitRevision)
            assertEquals("invalid", BuildConfig.pineGitTreeState)
            assertEquals("INVALID_FIXTURE_SHA256", BuildConfig.pineFixtureSha256)
            assertEquals(-1, BuildConfig.pineProfileHarnessVersion)
        } else {
            assertTrue(BuildConfig.pineGitRevision.isNotBlank())
            assertTrue(BuildConfig.pineGitTreeState in setOf("clean", "dirty"))
            assertTrue(Regex("^[0-9a-f]{64}$").matches(BuildConfig.pineFixtureSha256))
            assertTrue(BuildConfig.pineProfileHarnessVersion > 0)
        }
    }

    private fun assetText(name: String): String =
        InstrumentationRegistry.getInstrumentation().context.assets.open(name).bufferedReader().use { it.readText() }

    private fun runActivityProfile(profile: PineNativeProfileKind): PineNativeProfileResult {
        return withValidProfileMetadata {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val output = File(context.filesDir, "pine-profile-result.json")
        assertTrue(output.delete() || !output.exists())
        val runId = UUID.randomUUID().toString()
        val intent = Intent(context, PineNativeDemoActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            putExtra("dev.pine.sample.PROFILE", profile.wireValue)
            putExtra("dev.pine.sample.RUN_ID", runId)
            putExtra("dev.pine.sample.WARMUP_MS", 250L)
            putExtra("dev.pine.sample.MEASURE_MS", 2_000L)
            putExtra("dev.pine.sample.SCROLL_SPEED", 600.0)
            putExtra("dev.pine.sample.ACCESSIBILITY_CADENCE_MS", 250L)
        }
        context.startActivity(intent)
        val deadline = SystemClock.elapsedRealtime() + 15_000L
        while (!output.isFile && SystemClock.elapsedRealtime() < deadline) {
            SystemClock.sleep(25L)
        }
        assertTrue("profile controller did not write ${output.absolutePath}", output.isFile)
        val result = PineNativeProfileJSON.decodeAndValidate(output.readText())
        assertEquals(runId, result.runId)
        assertEquals(profile, result.profile)
        result
        }
    }

    private fun runControllerFailure(
        profile: PineNativeProfileKind,
        trigger: (PineNativeProfileController) -> Unit,
    ): PineNativeProfileResult = withValidProfileMetadata {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val output = File(context.filesDir, "pine-profile-result.json")
        assertTrue(output.delete() || !output.exists())
        shellOutput("logcat -c")
        val runId = UUID.randomUUID().toString()
        val intent = Intent(context, PineNativeDemoActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            putExtra(PineNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<PineNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                activity.scrollView.setXhtml(PineNativeRendererSample.longXhtmlFixture(64))
                val controller = PineNativeProfileController(activity, activity.scrollView, testLaunch(runId, profile))
                controller.start()
                controller.doFrame(System.nanoTime())
                SystemClock.sleep(2L)
                controller.doFrame(System.nanoTime())
                assertEquals(
                    PineNativeProfileRecorderState.MEASURING,
                    PineNativeProfileRecorder.current?.state,
                )
                trigger(controller)
            }
            waitForFile(output)
            val result = PineNativeProfileJSON.decodeAndValidate(output.readText())
            assertEquals(PineNativeProfileStatus.FAILED, result.status)
            assertSingleMarker(runId, profile, result)
            result
        }
    }

    private fun runControllerWarmupFailure(
        trigger: (PineNativeProfileController) -> Unit,
    ): PineNativeProfileResult = withValidProfileMetadata {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val output = File(context.filesDir, "pine-profile-result.json")
        assertTrue(output.delete() || !output.exists())
        shellOutput("logcat -c")
        val runId = UUID.randomUUID().toString()
        val intent = Intent(context, PineNativeDemoActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            putExtra(PineNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<PineNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                activity.scrollView.setXhtml(PineNativeRendererSample.longXhtmlFixture(64))
                val controller = PineNativeProfileController(
                    activity,
                    activity.scrollView,
                    testLaunch(runId, PineNativeProfileKind.SCROLL),
                )
                controller.start()
                controller.doFrame(System.nanoTime())
                assertEquals(
                    PineNativeProfileRecorderState.WARMING_UP,
                    PineNativeProfileRecorder.current?.state,
                )
                trigger(controller)
            }
            waitForFile(output)
            val result = PineNativeProfileJSON.decodeAndValidate(output.readText())
            assertEquals(PineNativeProfileStatus.FAILED, result.status)
            assertSingleMarker(runId, PineNativeProfileKind.SCROLL, result)
            result
        }
    }

    private fun profileIntent(
        context: android.content.Context,
        runId: String,
        profile: PineNativeProfileKind,
    ): Intent = Intent(context, PineNativeDemoActivity::class.java).apply {
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        putExtra("dev.pine.sample.PROFILE", profile.wireValue)
        putExtra("dev.pine.sample.RUN_ID", runId)
        putExtra("dev.pine.sample.WARMUP_MS", 1L)
        putExtra("dev.pine.sample.MEASURE_MS", 2_000L)
        putExtra("dev.pine.sample.SCROLL_SPEED", 600.0)
        putExtra("dev.pine.sample.ACCESSIBILITY_CADENCE_MS", 250L)
    }

    private fun assertSingleMarker(
        runId: String,
        profile: PineNativeProfileKind,
        result: PineNativeProfileResult,
    ) {
        val expected = PineNativeProfileOutput.marker(
            runId,
            profile.wireValue,
            result.status.wireValue,
            result.error?.stage?.wireValue,
            "pine-profile-result.json",
        )
        val markers = shellOutput("logcat -d -v raw -s PineNativeProfile:I")
            .lineSequence()
            .filter { it.startsWith("PINE_PROFILE_RESULT runId=$runId profile=${profile.wireValue} ") }
            .toList()
        assertEquals(listOf(expected), markers)
    }

    private fun assertLifecycleInterruption(afterReadyFrame: Boolean) {
        withValidProfileMetadata {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val output = File(context.filesDir, "pine-profile-result.json")
        assertTrue(output.delete() || !output.exists())
        shellOutput("logcat -c")
        val runId = UUID.randomUUID().toString()
        val intent = Intent(context, PineNativeDemoActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            putExtra(PineNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        lateinit var controller: PineNativeProfileController
        ActivityScenario.launch<PineNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                if (afterReadyFrame) {
                    activity.scrollView.setXhtml(PineNativeRendererSample.longXhtmlFixture(64))
                    assertTrue(activity.scrollView.width > 0)
                    assertTrue(activity.scrollView.textView.contentHeight > activity.scrollView.height)
                }
                controller = PineNativeProfileController(
                    activity,
                    activity.scrollView,
                    PineNativeProfileLaunchConfiguration(
                        runId,
                        PineNativeProfileKind.SCROLL,
                        PineNativeProfileConfiguration.validated(
                            PineNativeProfileKind.SCROLL,
                            5_000_000_000L,
                            2_000_000_000L,
                            600.0,
                            250_000_000L,
                        ),
                    ),
                )
                controller.start()
                if (afterReadyFrame) controller.doFrame(System.nanoTime())
                if (afterReadyFrame) {
                    controller.interrupt()
                } else {
                    controller.stop()
                }
                controller.stop()
                controller.interrupt()
            }
            waitForFile(output)
            val firstBytes = output.readBytes()
            val firstModified = output.lastModified()
            val result = PineNativeProfileJSON.decodeAndValidate(firstBytes.toString(Charsets.UTF_8))
            assertEquals(runId, result.runId)
            assertEquals(PineNativeProfileStatus.FAILED, result.status)
            assertEquals(PineNativeProfileFailureStage.LIFECYCLE_INTERRUPTED, result.error?.stage)
            scenario.onActivity {
                controller.stop()
                controller.interrupt()
                controller.doFrame(System.nanoTime())
            }
            SystemClock.sleep(100L)
            assertEquals(firstModified, output.lastModified())
            assertTrue(firstBytes.contentEquals(output.readBytes()))
        }
        val expectedMarker = PineNativeProfileOutput.marker(
            runId,
            PineNativeProfileKind.SCROLL.wireValue,
            PineNativeProfileStatus.FAILED.wireValue,
            PineNativeProfileFailureStage.LIFECYCLE_INTERRUPTED.wireValue,
            output.name,
        )
        val markers = shellOutput("logcat -d -v raw -s PineNativeProfile:I")
            .lineSequence()
            .filter { it.startsWith("PINE_PROFILE_RESULT runId=$runId profile=scroll ") }
            .toList()
        assertEquals(listOf(expectedMarker), markers)
        }
    }

    private fun waitForFile(output: File) {
        val deadline = SystemClock.elapsedRealtime() + 5_000L
        while (!output.isFile && SystemClock.elapsedRealtime() < deadline) {
            SystemClock.sleep(25L)
        }
        assertTrue("profile controller did not write ${output.absolutePath}", output.isFile)
    }

    private fun shellOutput(command: String): String {
        val descriptor = InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)
        return FileInputStream(descriptor.fileDescriptor).bufferedReader().use { it.readText() }
    }

    private fun assertDisplayModeSamplesAreAtomic(result: PineNativeProfileResult) {
        assertTrue(result.display.callbackStartOffsetNs.isNotEmpty())
        assertEquals(result.display.callbackStartOffsetNs.size, result.display.displayModeId.size)
        assertEquals(
            result.display.callbackStartOffsetNs.size,
            result.display.displayModeRefreshRateHz.size,
        )
        assertTrue(result.display.displayModeRefreshRateHz.all { it > 0.0 })
    }

    private fun assertEncodedMutationsRejected(
        source: String,
        mutations: List<Pair<String, (JSONObject) -> Unit>>,
    ) {
        val accepted = mutableListOf<String>()
        for ((name, mutate) in mutations) {
            val result = PineNativeProfileJSON.decodeAndValidate(source)
            mutate(result.root)
            if (runCatching { PineNativeProfileJSON.encodeValidated(result) }.isSuccess) {
                accepted += name
            }
        }
        assertTrue("encodeValidated accepted shared-invalid mutations: $accepted", accepted.isEmpty())
    }

    private fun androidResult(): JSONObject = JSONObject(assetText("passing-scroll.json")).apply {
        getJSONObject("platform").put("name", "android")
        getJSONObject("footprint").put("metric", "pss")
        getJSONObject("display").apply {
            put("activeDisplayModeRefreshRateHz", 120.0)
            put("cadenceSource", "display_mode")
            put("scheduledPeriodNs", JSONArray())
            put("displayModeId", JSONArray(listOf(1, 1)))
            put("displayModeRefreshRateHz", JSONArray(listOf(120.0, 120.0)))
        }
    }

    private fun currentRunResult(runId: String): PineNativeProfileResult {
        val metadata = PineNativeProfileMetadata.current()
        val configuration = PineNativeProfileConfiguration.validated(
            profile = PineNativeProfileKind.SCROLL,
            warmupDurationNs = 2_000_000_000,
            measureDurationNs = 10_000_000_000,
            scrollSpeedLogicalPxPerSecond = 600.0,
            accessibilityCadenceNs = 250_000_000,
        )
        val recorder = PineNativeProfileRecorder(PineNativeProfileBufferCapacities(configuration.sampleCapacity))
        assertTrue(recorder.beginWarmup())
        assertTrue(recorder.beginMeasurement(0))
        val callbackStarts = listOf(0L, 2_500_000_000L, 5_000_000_000L, 7_500_000_000L)
        for ((index, startNs) in callbackStarts.withIndex()) {
            assertTrue(
                recorder.recordAndroidCallback(
                    startNs = startNs,
                    intervalNs = if (index == 0) 0 else callbackStarts[index] - callbackStarts[index - 1],
                    hasInterval = index > 0,
                    modeId = 7,
                    modeRefreshRateHz = 120.0,
                ),
            )
            assertEquals(
                PineNativeProfileSampleResult.ACCEPTED,
                recorder.recordDraw(startNs, 1_000_000),
            )
        }
        val cadence = PineNativeProfileStatistics.androidCadence(
            warmupCallbackIntervalNs = longArrayOf(8_333_333),
            measurementCallbackIntervalNs = recorder.callbackIntervalNs.values().toLongArray(),
            displayModeId = recorder.displayModeId.values().toLongArray(),
            displayModeRefreshRateHz = recorder.displayModeRefreshRateHz.values().toDoubleArray(),
            activeDisplayModeRefreshRateHz = 120.0,
        )
        val invariantValues = PineNativeProfileInvariants.evaluate(
            profile = PineNativeProfileKind.SCROLL,
            measureDurationNs = configuration.measureDurationNs,
            callbackCount = recorder.callbackStartOffsetNs.count,
            drawStartOffsetNs = recorder.drawStartOffsetNs.values(),
            queryPairStartOffsetNs = emptyList(),
            itemCount = emptyList(),
            firstExtractionDelta = emptyList(),
            cachedExtractionDelta = emptyList(),
            coreRelayoutAttemptDelta = recorder.coreRelayoutAttemptCount,
            hostShaperInvocationDelta = recorder.hostShaperInvocationCount,
            accessibilityExtractionAttemptDelta = recorder.accessibilityExtractionAttemptCount,
            visibleBufferResizeDelta = 0,
            absoluteDistanceLogicalPx = 900.0,
        )
        val isEmulator = PineNativeProfileEnvironment.isEmulator(
            Build.FINGERPRINT,
            Build.MODEL,
            Build.PRODUCT,
        )
        val cleanTree = metadata.gitTreeState == "clean"
        val pssBytes = PineNativeProfileEnvironment.currentPssBytes()
        return PineNativeProfileJSON.createValidated(
            runId = runId,
            status = PineNativeProfileStatus.PASSED,
            error = null,
            platform = PineNativeProfilePlatform(
                PineNativeProfilePlatformName.ANDROID,
                Build.VERSION.RELEASE,
                Build.MODEL,
                isEmulator,
            ),
            profile = PineNativeProfileKind.SCROLL,
            fixture = PineNativeProfileFixture(
                name = "long-xhtml-horizontal",
                repetitions = 64,
                utf8Sha256 = metadata.fixtureSha256,
            ),
            build = PineNativeProfileBuild(
                gitRevision = metadata.gitRevision,
                gitTreeState = metadata.gitTreeState,
                appVersion = BuildConfig.VERSION_NAME,
                buildConfiguration = currentBuildConfiguration(),
                ffiAbiVersion = PineNativeRendererSample().abiVersion(),
                profileHarnessVersion = metadata.harnessVersion,
            ),
            configuration = PineNativeProfileConfigurationObservation(
                configuration.warmupDurationNs,
                configuration.measureDurationNs,
                configuration.scrollSpeedLogicalPxPerSecond,
                configuration.accessibilityCadenceNs,
                configuration.sampleCapacity,
            ),
            environment = PineNativeProfileEnvironmentObservation("unknown", false, "unknown"),
            display = PineNativeProfileDisplay(
                maximumRefreshRateHz = 120.0,
                activeDisplayModeRefreshRateHz = 120.0,
                observedEffectiveRefreshRateHz = 120.0,
                requestedFrameRateRangeHz = PineNativeProfileRequestedFrameRateRangeHz(80.0, 120.0, 120.0),
                cadenceSource = "display_mode",
                nominalPeriodNs = cadence.nominalPeriodNs,
                callbackStartOffsetNs = recorder.callbackStartOffsetNs.values(),
                callbackIntervalNs = recorder.callbackIntervalNs.values(),
                scheduledPeriodNs = emptyList(),
                displayModeId = recorder.displayModeId.values(),
                displayModeRefreshRateHz = recorder.displayModeRefreshRateHz.values(),
                displayModeChangeCount = 0,
                sampleOverflowCount = recorder.displaySampleOverflowCount.toLong(),
                summaryMs = PineNativeProfileStatistics.summaryMilliseconds(
                    recorder.callbackIntervalNs.values().toLongArray(),
                ),
                estimatedMissedPeriods = cadence.estimatedMissedPeriods,
                missedEstimateUnavailableReason = cadence.unavailableReason?.wireValue,
            ),
            scroll = PineNativeProfileScroll(
                viewportWidthLogicalPx = 100.0,
                viewportHeightLogicalPx = 100.0,
                contentHeightLogicalPx = 1_000.0,
                startOffsetLogicalPx = 0.0,
                endOffsetLogicalPx = 900.0,
                absoluteDistanceLogicalPx = 900.0,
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
                queryPairCount = 0,
                queryPairStartOffsetNs = emptyList(),
                firstQueryDurationNs = emptyList(),
                cachedQueryDurationNs = emptyList(),
                itemCount = emptyList(),
                firstQueryExtractionDelta = emptyList(),
                cachedQueryExtractionDelta = emptyList(),
                sampleOverflowCount = recorder.accessibilitySampleOverflowCount.toLong(),
                firstQuerySummaryMs = null,
                cachedQuerySummaryMs = null,
                extractionAttemptDelta = recorder.accessibilityExtractionAttemptCount,
            ),
            footprint = PineNativeProfileFootprint("pss", pssBytes, pssBytes, 0),
            counters = PineNativeProfileCounters(
                recorder.coreRelayoutAttemptCount,
                recorder.hostShaperInvocationCount,
                0,
                0,
                recorder.imageDrawCount,
            ),
            invariants = PineNativeProfileReportedInvariants(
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
            ),
            baselineEligibility = PineNativeProfileBaselineEligibility(
                physicalDevice = !isEmulator,
                lowPowerModeDisabled = true,
                cleanGitTree = cleanTree,
                displayModeStable = true,
                requestedOrScheduledCadenceAtLeast115Hz = true,
                eligibleFor120HzBaseline = !isEmulator && cleanTree,
            ),
            measurementNotes = listOf("instrumentation contract sample"),
        )
    }

    private fun currentBuildConfiguration(): String =
        BuildConfig.FLAVOR + BuildConfig.BUILD_TYPE.replaceFirstChar { it.uppercaseChar() }

    private fun testLaunch(
        runId: String,
        profile: PineNativeProfileKind,
    ): PineNativeProfileLaunchConfiguration = PineNativeProfileLaunchConfiguration(
        runId,
        profile,
        PineNativeProfileConfiguration.validated(
            profile,
            1_000_000L,
            2_000_000_000L,
            600.0,
            250_000_000L,
        ),
    )

    private fun controllerSampleCapacity(profile: PineNativeProfileKind): Int =
        testLaunch(UUID.randomUUID().toString(), profile).configuration.sampleCapacity

    private fun <T> withValidProfileMetadata(operation: () -> T): T {
        val previous = PineNativeProfileMetadata.providerForInstrumentation
        PineNativeProfileMetadata.providerForInstrumentation = PineNativeProfileMetadataProvider {
            PineNativeProfileBuildMetadata(
                gitRevision = "0123456789abcdef0123456789abcdef01234567",
                gitTreeState = "clean",
                fixtureSha256 = assetText("fixture.sha256").trim(),
                harnessVersion = 1,
            )
        }
        return try {
            operation()
        } finally {
            PineNativeProfileMetadata.providerForInstrumentation = previous
        }
    }

    private fun JSONObject.setSaturatingAndroidCadence(refreshRateHz: Double) {
        getJSONObject("display").apply {
            put("activeDisplayModeRefreshRateHz", refreshRateHz)
            put("displayModeRefreshRateHz", JSONArray(listOf(refreshRateHz, refreshRateHz)))
            put("nominalPeriodNs", Long.MAX_VALUE)
            put("estimatedMissedPeriods", JSONObject.NULL)
            put("missedEstimateUnavailableReason", "cadence_mismatch")
        }
        getJSONObject("baselineEligibility").apply {
            put("requestedOrScheduledCadenceAtLeast115Hz", false)
            put("eligibleFor120HzBaseline", false)
        }
    }
}
