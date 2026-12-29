@file:JvmName("PineNativeProfileProbe")

package dev.pine.sample

fun interface PineNativeProfileFailureListener {
    fun onFailure(stage: PineNativeProfileFailureStage, message: String)
}

object PineNativeProfileFailureChannel {
    @Volatile
    private var notified = false

    @Volatile
    var listener: PineNativeProfileFailureListener? = null
        set(value) {
            synchronized(this) {
                field = value
                notified = false
            }
        }

    fun report(stage: PineNativeProfileFailureStage, message: String): Boolean {
        val target = synchronized(this) {
            if (notified) null else listener?.also { notified = true }
        }
        target ?: return false
        target.onFailure(stage, message)
        return true
    }
}

public inline fun <T> pineProfileDraw(operation: () -> T): T {
    val startNs = System.nanoTime()
    return try {
        operation()
    } finally {
        val recorder = PineNativeProfileRecorder.current
        if (recorder?.recordDraw(startNs, System.nanoTime() - startNs) ==
            PineNativeProfileSampleResult.TERMINAL && recorder.drawSampleOverflowCount > 0
        ) {
            PineNativeProfileFailureChannel.report(
                PineNativeProfileFailureStage.SAMPLE_OVERFLOW,
                "draw sample buffer overflowed",
            )
        }
    }
}

public inline fun pineProfileViewDraw(operation: () -> Unit) {
    try {
        pineProfileDraw(operation)
    } catch (error: Throwable) {
        val recorder = PineNativeProfileRecorder.current
        val stage = if (recorder != null &&
            (recorder.drawSampleOverflowCount > 0 || recorder.visibleLookupSampleOverflowCount > 0)
        ) {
            PineNativeProfileFailureStage.SAMPLE_OVERFLOW
        } else {
            PineNativeProfileFailureStage.DRAW
        }
        if (!PineNativeProfileFailureChannel.report(
                stage,
                error.message ?: error.javaClass.simpleName,
            )
        ) {
            throw error
        }
    }
}

public inline fun <T> pineProfileVisibleLookup(operation: () -> T): T = operation()

public inline fun <T> pineProfileCoreRelayout(operation: () -> T): T {
    PineNativeProfileRecorder.current?.recordCoreRelayoutAttempt()
    return operation()
}

public inline fun <T> pineProfileHostShapeRun(operation: () -> T): T {
    PineNativeProfileRecorder.current?.recordHostShaperInvocation()
    return operation()
}

public inline fun <T> pineProfileDrawTextRun(operation: () -> T): T = operation()

public inline fun <T> pineProfileDrawImage(operation: () -> T): T {
    PineNativeProfileRecorder.current?.recordImageDraw()
    return operation()
}

public inline fun <T> pineProfileAccessibilityAccessor(operation: () -> T): T = operation()

public inline fun <T> pineProfileAccessibilityExtraction(operation: () -> T): T {
    PineNativeProfileRecorder.current?.recordAccessibilityExtractionAttempt()
    return operation()
}

public inline fun <T> pineProfileAccessibilityCacheUpdate(operation: () -> T): T = operation()

public inline fun <T> pineProfileViewportUpdate(operation: () -> T): T = operation()

public inline fun pineProfilePrepareLayout(layoutHandle: Long) {
    PineNativeProfileRecorder.current?.let { recorder ->
        PineNativeProfileClock.nativePrepareProfileRecorder(layoutHandle, recorder)
    }
}

/**
 * Android's System.nanoTime and native CLOCK_MONOTONIC are elapsed realtime clocks with the
 * same boot-relative time base. The profile JNI entry uses this shared domain for sample offsets.
 */
object PineNativeProfileClock {
    @JvmStatic external fun nativeNowNs(): Long

    @JvmStatic external fun nativeVisibleBufferResizeCount(): Long

    @JvmStatic external fun nativeSetVisibleBufferCapacityForInstrumentation(
        layoutHandle: Long,
        capacity: Int,
    )

    @JvmStatic external fun nativeProfileRecorderLookupCountForInstrumentation(): Long

    @JvmStatic external fun nativePrepareProfileRecorder(
        layoutHandle: Long,
        recorder: Any,
    )
}
