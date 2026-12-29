package dev.pine.sample

import android.content.Context
import android.os.Debug
import android.system.Os
import java.io.File
import java.io.FileOutputStream
import java.util.Locale

class PineNativeProfileLongBuffer(val capacity: Int) {
    private val storage: LongArray
    var count: Int = 0
        private set

    init {
        require(capacity in 1..8_192) { "primitive sample capacity must be between 1 and 8192" }
        storage = LongArray(capacity)
    }

    val canAppend: Boolean
        get() = count < capacity

    fun append(value: Long): Boolean {
        if (!canAppend) return false
        appendUnchecked(value)
        return true
    }

    internal fun appendUnchecked(value: Long) {
        check(canAppend)
        storage[count] = value
        count += 1
    }

    fun values(): List<Long> = storage.copyOf(count).asList()
}

class PineNativeProfileDoubleBuffer(val capacity: Int) {
    private val storage: DoubleArray
    var count: Int = 0
        private set

    init {
        require(capacity in 1..8_192) { "primitive sample capacity must be between 1 and 8192" }
        storage = DoubleArray(capacity)
    }

    val canAppend: Boolean
        get() = count < capacity

    fun append(value: Double): Boolean {
        require(value.isFinite())
        if (!canAppend) return false
        appendUnchecked(value)
        return true
    }

    internal fun appendUnchecked(value: Double) {
        require(value.isFinite())
        check(canAppend)
        storage[count] = value
        count += 1
    }

    fun values(): List<Double> = storage.copyOf(count).asList()
}

data class PineNativeProfileBufferCapacities(
    val callbackStart: Int,
    val callbackInterval: Int,
    val scheduledPeriod: Int,
    val displayModeId: Int,
    val displayModeRefreshRate: Int,
    val drawStart: Int,
    val drawDuration: Int,
    val lookupStart: Int,
    val lookupDuration: Int,
    val accessibilityStart: Int,
    val accessibilityFirstDuration: Int,
    val accessibilityCachedDuration: Int,
    val accessibilityItemCount: Int,
    val accessibilityFirstExtractionDelta: Int,
    val accessibilityCachedExtractionDelta: Int,
) {
    constructor(all: Int) : this(
        all, all, all, all, all, all, all, all, all, all, all, all, all, all, all,
    )

    init {
        listOf(
            callbackStart,
            callbackInterval,
            scheduledPeriod,
            displayModeId,
            displayModeRefreshRate,
            drawStart,
            drawDuration,
            lookupStart,
            lookupDuration,
            accessibilityStart,
            accessibilityFirstDuration,
            accessibilityCachedDuration,
            accessibilityItemCount,
            accessibilityFirstExtractionDelta,
            accessibilityCachedExtractionDelta,
        ).forEach { require(it in 1..8_192) }
    }
}

class PineNativeProfileAccessibilityBuffer(
    startCapacity: Int,
    firstDurationCapacity: Int = startCapacity,
    cachedDurationCapacity: Int = startCapacity,
    itemCountCapacity: Int = startCapacity,
    firstExtractionDeltaCapacity: Int = startCapacity,
    cachedExtractionDeltaCapacity: Int = startCapacity,
) {
    val startOffsetNs = PineNativeProfileLongBuffer(startCapacity)
    val firstDurationNs = PineNativeProfileLongBuffer(firstDurationCapacity)
    val cachedDurationNs = PineNativeProfileLongBuffer(cachedDurationCapacity)
    val itemCount = PineNativeProfileLongBuffer(itemCountCapacity)
    val firstExtractionDelta = PineNativeProfileLongBuffer(firstExtractionDeltaCapacity)
    val cachedExtractionDelta = PineNativeProfileLongBuffer(cachedExtractionDeltaCapacity)

    val count: Int
        get() = startOffsetNs.count

    val canAppendPair: Boolean
        get() = startOffsetNs.canAppend &&
            firstDurationNs.canAppend &&
            cachedDurationNs.canAppend &&
            itemCount.canAppend &&
            firstExtractionDelta.canAppend &&
            cachedExtractionDelta.canAppend

    fun append(
        startOffsetNs: Long,
        firstDurationNs: Long,
        cachedDurationNs: Long,
        itemCount: Long,
        firstExtractionDelta: Long,
        cachedExtractionDelta: Long,
    ): Boolean {
        if (!canAppendPair) return false
        appendReserved(
            startOffsetNs,
            firstDurationNs,
            cachedDurationNs,
            itemCount,
            firstExtractionDelta,
            cachedExtractionDelta,
        )
        return true
    }

    internal fun appendReserved(
        startOffsetNs: Long,
        firstDurationNs: Long,
        cachedDurationNs: Long,
        itemCount: Long,
        firstExtractionDelta: Long,
        cachedExtractionDelta: Long,
    ) {
        check(canAppendPair)
        this.startOffsetNs.appendUnchecked(startOffsetNs)
        this.firstDurationNs.appendUnchecked(firstDurationNs)
        this.cachedDurationNs.appendUnchecked(cachedDurationNs)
        this.itemCount.appendUnchecked(itemCount)
        this.firstExtractionDelta.appendUnchecked(firstExtractionDelta)
        this.cachedExtractionDelta.appendUnchecked(cachedExtractionDelta)
    }
}

enum class PineNativeProfileRecorderState {
    WAITING_FOR_LAYOUT,
    WARMING_UP,
    MEASURING,
    WRITING,
    TERMINAL,
}

enum class PineNativeProfileSampleResult(val jniCode: Int) {
    ACCEPTED(0),
    OUTSIDE_MEASUREMENT(1),
    TERMINAL(2),
}

class PineNativeProfileRecorder(capacities: PineNativeProfileBufferCapacities) {
    val callbackStartOffsetNs = PineNativeProfileLongBuffer(capacities.callbackStart)
    val callbackIntervalNs = PineNativeProfileLongBuffer(capacities.callbackInterval)
    val warmupCallbackIntervalNs = PineNativeProfileLongBuffer(capacities.callbackInterval)
    val scheduledPeriodNs = PineNativeProfileLongBuffer(capacities.scheduledPeriod)
    val displayModeId = PineNativeProfileLongBuffer(capacities.displayModeId)
    val displayModeRefreshRateHz = PineNativeProfileDoubleBuffer(capacities.displayModeRefreshRate)
    val drawStartOffsetNs = PineNativeProfileLongBuffer(capacities.drawStart)
    val drawDurationNs = PineNativeProfileLongBuffer(capacities.drawDuration)
    val visibleLookupStartOffsetNs = PineNativeProfileLongBuffer(capacities.lookupStart)
    val visibleLookupDurationNs = PineNativeProfileLongBuffer(capacities.lookupDuration)
    val accessibility = PineNativeProfileAccessibilityBuffer(
        capacities.accessibilityStart,
        capacities.accessibilityFirstDuration,
        capacities.accessibilityCachedDuration,
        capacities.accessibilityItemCount,
        capacities.accessibilityFirstExtractionDelta,
        capacities.accessibilityCachedExtractionDelta,
    )

    var state = PineNativeProfileRecorderState.WAITING_FOR_LAYOUT
        private set
    var measurementStartNs: Long = 0
        private set
    var measurementEndNs: Long = 0
        private set
    var measureDurationNs: Long = 0
        private set
    var displaySampleOverflowCount = 0
        private set
    var drawSampleOverflowCount = 0
        private set
    var visibleLookupSampleOverflowCount = 0
        private set
    var accessibilitySampleOverflowCount = 0
        private set
    var coreRelayoutAttemptCount = 0L
        private set
    var hostShaperInvocationCount = 0L
        private set
    var accessibilityExtractionAttemptCount = 0L
        private set
    var imageDrawCount = 0L
        private set
    private var accessibilityPairReservedStartNs: Long? = null

    val hasSampleOverflow: Boolean
        get() = displaySampleOverflowCount > 0 ||
            drawSampleOverflowCount > 0 ||
            visibleLookupSampleOverflowCount > 0 ||
            accessibilitySampleOverflowCount > 0

    fun beginWarmup(): Boolean {
        if (state != PineNativeProfileRecorderState.WAITING_FOR_LAYOUT) return false
        state = PineNativeProfileRecorderState.WARMING_UP
        return true
    }

    fun beginMeasurement(
        startNs: Long,
        durationNs: Long = Long.MAX_VALUE - startNs,
    ): Boolean {
        if (state != PineNativeProfileRecorderState.WARMING_UP || startNs < 0 || durationNs <= 0) return false
        measurementStartNs = startNs
        measureDurationNs = durationNs
        measurementEndNs = Math.addExact(startNs, durationNs)
        state = PineNativeProfileRecorderState.MEASURING
        return true
    }

    fun beginWriting(): Boolean {
        if (state != PineNativeProfileRecorderState.MEASURING) return false
        state = PineNativeProfileRecorderState.WRITING
        return true
    }

    fun finish(): Boolean {
        if (state != PineNativeProfileRecorderState.WRITING) return false
        state = PineNativeProfileRecorderState.TERMINAL
        return true
    }

    fun recordDraw(startNs: Long, durationNs: Long): PineNativeProfileSampleResult =
        recordPair(
            drawStartOffsetNs,
            drawDurationNs,
            startNs,
            durationNs,
        ) {
            drawSampleOverflowCount += 1
        }

    fun recordVisibleLookup(startNs: Long, durationNs: Long): PineNativeProfileSampleResult =
        recordPair(
            visibleLookupStartOffsetNs,
            visibleLookupDurationNs,
            startNs,
            durationNs,
        ) {
            visibleLookupSampleOverflowCount += 1
        }

    fun recordVisibleLookupOffset(startOffsetNs: Long, durationNs: Long): PineNativeProfileSampleResult {
        if (state != PineNativeProfileRecorderState.MEASURING) return PineNativeProfileSampleResult.TERMINAL
        return recordVisibleLookup(Math.addExact(measurementStartNs, startOffsetNs), durationNs)
    }

    fun recordVisibleLookupOffsetCode(startOffsetNs: Long, durationNs: Long): Int =
        recordVisibleLookupOffset(startOffsetNs, durationNs).jniCode

    fun recordAndroidCallback(
        startNs: Long,
        intervalNs: Long,
        hasInterval: Boolean,
        modeId: Long,
        modeRefreshRateHz: Double,
    ): Boolean {
        if (state != PineNativeProfileRecorderState.MEASURING) return false
        require(startNs >= measurementStartNs)
        require(!hasInterval || intervalNs > 0)
        require(modeId >= 0 && modeRefreshRateHz.isFinite() && modeRefreshRateHz > 0)
        val hasCapacity = callbackStartOffsetNs.canAppend &&
            displayModeId.canAppend &&
            displayModeRefreshRateHz.canAppend &&
            (!hasInterval || callbackIntervalNs.canAppend)
        if (!hasCapacity) return terminateDisplayOverflow()
        callbackStartOffsetNs.appendUnchecked(startNs - measurementStartNs)
        if (hasInterval) callbackIntervalNs.appendUnchecked(intervalNs)
        displayModeId.appendUnchecked(modeId)
        displayModeRefreshRateHz.appendUnchecked(modeRefreshRateHz)
        return true
    }

    fun recordWarmupCallbackInterval(intervalNs: Long): Boolean {
        if (state != PineNativeProfileRecorderState.WARMING_UP) return false
        require(intervalNs > 0)
        if (!warmupCallbackIntervalNs.append(intervalNs)) return terminateDisplayOverflow()
        return true
    }

    fun recordIosCallback(startNs: Long, intervalNs: Long?, scheduledPeriod: Long): Boolean {
        if (state != PineNativeProfileRecorderState.MEASURING) return false
        require(startNs >= measurementStartNs)
        require(intervalNs == null || intervalNs > 0)
        require(scheduledPeriod > 0)
        val hasCapacity = callbackStartOffsetNs.canAppend &&
            scheduledPeriodNs.canAppend &&
            (intervalNs == null || callbackIntervalNs.canAppend)
        if (!hasCapacity) return terminateDisplayOverflow()
        callbackStartOffsetNs.appendUnchecked(startNs - measurementStartNs)
        if (intervalNs != null) callbackIntervalNs.appendUnchecked(intervalNs)
        scheduledPeriodNs.appendUnchecked(scheduledPeriod)
        return true
    }

    fun recordAccessibilityPair(
        startNs: Long,
        firstDurationNs: Long,
        cachedDurationNs: Long,
        itemCount: Long,
        firstExtractionDelta: Long,
        cachedExtractionDelta: Long,
    ): PineNativeProfileSampleResult {
        val reservation = reserveAccessibilityPair(startNs)
        if (reservation != PineNativeProfileSampleResult.ACCEPTED) return reservation
        return commitAccessibilityPair(
            startNs,
            firstDurationNs,
            cachedDurationNs,
            itemCount,
            firstExtractionDelta,
            cachedExtractionDelta,
        )
    }

    fun reserveAccessibilityPair(startNs: Long): PineNativeProfileSampleResult {
        val range = classifySampleStart(startNs)
        if (range != PineNativeProfileSampleResult.ACCEPTED) return range
        check(accessibilityPairReservedStartNs == null)
        if (!accessibility.canAppendPair) {
            accessibilitySampleOverflowCount += 1
            state = PineNativeProfileRecorderState.TERMINAL
            return PineNativeProfileSampleResult.TERMINAL
        }
        accessibilityPairReservedStartNs = startNs
        return PineNativeProfileSampleResult.ACCEPTED
    }

    fun commitAccessibilityPair(
        startNs: Long,
        firstDurationNs: Long,
        cachedDurationNs: Long,
        itemCount: Long,
        firstExtractionDelta: Long,
        cachedExtractionDelta: Long,
    ): PineNativeProfileSampleResult {
        if (state != PineNativeProfileRecorderState.MEASURING) return PineNativeProfileSampleResult.TERMINAL
        require(accessibilityPairReservedStartNs == startNs)
        require(firstDurationNs >= 0 && cachedDurationNs >= 0)
        require(itemCount >= 0 && firstExtractionDelta >= 0 && cachedExtractionDelta >= 0)
        accessibility.appendReserved(
            startNs - measurementStartNs,
            firstDurationNs,
            cachedDurationNs,
            itemCount,
            firstExtractionDelta,
            cachedExtractionDelta,
        )
        accessibilityPairReservedStartNs = null
        return PineNativeProfileSampleResult.ACCEPTED
    }

    fun recordCoreRelayoutAttempt() {
        if (state == PineNativeProfileRecorderState.MEASURING) coreRelayoutAttemptCount += 1
    }

    fun recordHostShaperInvocation() {
        if (state == PineNativeProfileRecorderState.MEASURING) hostShaperInvocationCount += 1
    }

    fun recordAccessibilityExtractionAttempt() {
        if (state == PineNativeProfileRecorderState.MEASURING) accessibilityExtractionAttemptCount += 1
    }

    fun recordImageDraw() {
        if (state == PineNativeProfileRecorderState.MEASURING) imageDrawCount += 1
    }

    fun drawSummaryMilliseconds(): PineNativeProfileSummaryMs? =
        if (drawSampleOverflowCount == 0) {
            PineNativeProfileStatistics.summaryMilliseconds(drawDurationNs.values().toLongArray())
        } else {
            null
        }

    fun visibleLookupSummaryMilliseconds(): PineNativeProfileSummaryMs? =
        if (visibleLookupSampleOverflowCount == 0) {
            PineNativeProfileStatistics.summaryMilliseconds(visibleLookupDurationNs.values().toLongArray())
        } else {
            null
        }

    fun displaySummaryMilliseconds(): PineNativeProfileSummaryMs? =
        if (displaySampleOverflowCount == 0) {
            PineNativeProfileStatistics.summaryMilliseconds(callbackIntervalNs.values().toLongArray())
        } else {
            null
        }

    fun firstAccessibilitySummaryMilliseconds(): PineNativeProfileSummaryMs? =
        if (accessibilitySampleOverflowCount == 0) {
            PineNativeProfileStatistics.summaryMilliseconds(accessibility.firstDurationNs.values().toLongArray())
        } else {
            null
        }

    fun cachedAccessibilitySummaryMilliseconds(): PineNativeProfileSummaryMs? =
        if (accessibilitySampleOverflowCount == 0) {
            PineNativeProfileStatistics.summaryMilliseconds(accessibility.cachedDurationNs.values().toLongArray())
        } else {
            null
        }

    private fun terminateDisplayOverflow(): Boolean {
        displaySampleOverflowCount += 1
        state = PineNativeProfileRecorderState.TERMINAL
        return false
    }

    private inline fun recordPair(
        starts: PineNativeProfileLongBuffer,
        durations: PineNativeProfileLongBuffer,
        startNs: Long,
        durationNs: Long,
        onOverflow: () -> Unit,
    ): PineNativeProfileSampleResult {
        require(durationNs >= 0)
        val range = classifySampleStart(startNs)
        if (range != PineNativeProfileSampleResult.ACCEPTED) return range
        if (!starts.canAppend || !durations.canAppend) {
            onOverflow()
            state = PineNativeProfileRecorderState.TERMINAL
            return PineNativeProfileSampleResult.TERMINAL
        }
        starts.appendUnchecked(startNs - measurementStartNs)
        durations.appendUnchecked(durationNs)
        return PineNativeProfileSampleResult.ACCEPTED
    }

    private fun classifySampleStart(startNs: Long): PineNativeProfileSampleResult {
        if (state != PineNativeProfileRecorderState.MEASURING) return PineNativeProfileSampleResult.TERMINAL
        return if (startNs < measurementStartNs || startNs >= measurementEndNs) {
            PineNativeProfileSampleResult.OUTSIDE_MEASUREMENT
        } else {
            PineNativeProfileSampleResult.ACCEPTED
        }
    }

    companion object {
        @Volatile
        var current: PineNativeProfileRecorder? = null
    }
}

data class PineNativeProfileInvariantValues(
    val noCoreRelayoutDuringMeasurement: Boolean,
    val noHostShapingDuringMeasurement: Boolean,
    val noAccessibilityExtractionInScrollProfile: Boolean?,
    val noVisibleBufferGrowthAfterWarmup: Boolean,
    val displayAndDrawSamplesPresent: Boolean,
    val drawPresentInEveryQuarter: Boolean,
    val drawToCallbackRatioAtLeastHalf: Boolean,
    val scrollDistancePositive: Boolean,
    val accessibilityPairsPresentInEveryQuarter: Boolean?,
    val firstQueriesExtractOneNonEmptyTree: Boolean?,
    val cachedQueriesReuseExtraction: Boolean?,
)

object PineNativeProfileQuarterCounter {
    fun counts(startOffsetsNs: List<Long>, measureDurationNs: Long): List<Int> {
        require(measureDurationNs > 0)
        val counts = IntArray(4)
        for (start in startOffsetsNs) {
            require(start >= 0)
            if (start < measureDurationNs) {
                counts[(start * 4 / measureDurationNs).toInt().coerceAtMost(3)] += 1
            }
        }
        return counts.asList()
    }

    fun coversEveryQuarter(startOffsetsNs: List<Long>, measureDurationNs: Long): Boolean =
        counts(startOffsetsNs, measureDurationNs).all { it > 0 }
}

object PineNativeProfileInvariants {
    fun evaluate(
        profile: PineNativeProfileKind,
        measureDurationNs: Long,
        callbackCount: Int,
        drawStartOffsetNs: List<Long>,
        queryPairStartOffsetNs: List<Long>,
        itemCount: List<Long>,
        firstExtractionDelta: List<Long>,
        cachedExtractionDelta: List<Long>,
        coreRelayoutAttemptDelta: Long,
        hostShaperInvocationDelta: Long,
        accessibilityExtractionAttemptDelta: Long,
        visibleBufferResizeDelta: Long,
        absoluteDistanceLogicalPx: Double,
    ): PineNativeProfileInvariantValues {
        require(callbackCount >= 0)
        require(itemCount.size == firstExtractionDelta.size && itemCount.size == cachedExtractionDelta.size)
        val accessibility = profile == PineNativeProfileKind.ACCESSIBILITY
        return PineNativeProfileInvariantValues(
            noCoreRelayoutDuringMeasurement = coreRelayoutAttemptDelta == 0L,
            noHostShapingDuringMeasurement = hostShaperInvocationDelta == 0L,
            noAccessibilityExtractionInScrollProfile = if (accessibility) null else accessibilityExtractionAttemptDelta == 0L,
            noVisibleBufferGrowthAfterWarmup = visibleBufferResizeDelta == 0L,
            displayAndDrawSamplesPresent = callbackCount > 0 && drawStartOffsetNs.isNotEmpty(),
            drawPresentInEveryQuarter = PineNativeProfileQuarterCounter.coversEveryQuarter(drawStartOffsetNs, measureDurationNs),
            drawToCallbackRatioAtLeastHalf = callbackCount > 0 && drawStartOffsetNs.size * 2 >= callbackCount,
            scrollDistancePositive = absoluteDistanceLogicalPx > 0,
            accessibilityPairsPresentInEveryQuarter = if (accessibility) {
                PineNativeProfileQuarterCounter.coversEveryQuarter(queryPairStartOffsetNs, measureDurationNs)
            } else {
                null
            },
            firstQueriesExtractOneNonEmptyTree = if (accessibility) {
                itemCount.isNotEmpty() && itemCount.indices.all { itemCount[it] > 0 && firstExtractionDelta[it] == 1L }
            } else {
                null
            },
            cachedQueriesReuseExtraction = if (accessibility) {
                cachedExtractionDelta.isNotEmpty() && cachedExtractionDelta.all { it == 0L }
            } else {
                null
            },
        )
    }
}

object PineNativeProfileEnvironment {
    fun isEmulator(fingerprint: String, model: String, product: String): Boolean =
        fingerprint.startsWith("generic") ||
            model.contains("Emulator", ignoreCase = true) ||
            model.startsWith("sdk_") ||
            product.startsWith("sdk_")

    fun currentPssBytes(): Long = pssKilobytesToBytes(Debug.getPss())

    fun pssKilobytesToBytes(value: Long): Long {
        require(value >= 0)
        return Math.multiplyExact(value, 1_024L)
    }
}

object PineNativeProfileOutput {
    private const val OUTPUT_NAME = "pine-profile-result.json"

    private val androidOperations = PineNativeProfileAtomicWriter.Operations(
        createDirectories = { directory -> directory.isDirectory || directory.mkdirs() },
        writeAndSync = { file, bytes ->
            FileOutputStream(file).use { stream ->
                stream.write(bytes)
                stream.fd.sync()
            }
        },
        replace = { source, target -> Os.rename(source.absolutePath, target.absolutePath) },
        delete = File::delete,
    )

    fun writeAtomically(filesDir: File, bytes: ByteArray): File =
        PineNativeProfileAtomicWriter.writeAtomically(filesDir, OUTPUT_NAME, bytes, androidOperations)

    fun writeAtomically(context: Context, bytes: ByteArray): File = writeAtomically(context.filesDir, bytes)

    fun marker(
        runId: String,
        profile: String?,
        status: String,
        errorStage: String?,
        path: String?,
    ): String = listOf(
        "PINE_PROFILE_RESULT",
        "runId=${percentEncode(runId)}",
        "profile=${percentEncode(profile ?: "unknown")}",
        "status=${percentEncode(status)}",
        "errorStage=${percentEncode(errorStage ?: "none")}",
        "path=${percentEncode(path ?: "none")}",
    ).joinToString(" ")

    private fun percentEncode(value: String): String = buildString {
        for (byte in value.toByteArray(Charsets.UTF_8)) {
            val unsigned = byte.toInt() and 0xff
            val safe = unsigned in 'a'.code..'z'.code ||
                unsigned in 'A'.code..'Z'.code ||
                unsigned in '0'.code..'9'.code ||
                unsigned == '-'.code || unsigned == '.'.code || unsigned == '_'.code || unsigned == '~'.code
            if (safe) {
                append(unsigned.toChar())
            } else {
                append('%')
                append(String.format(Locale.ROOT, "%02X", unsigned))
            }
        }
    }
}
