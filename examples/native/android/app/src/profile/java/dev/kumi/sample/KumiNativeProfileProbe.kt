@file:JvmName("KumiNativeProfileProbe")

package dev.kumi.sample

fun interface KumiNativeProfileFailureListener {
    fun onFailure(stage: KumiNativeProfileFailureStage, message: String)
}

object KumiNativeProfileFailureChannel {
    @Volatile
    private var notified = false

    @Volatile
    var listener: KumiNativeProfileFailureListener? = null
        set(value) {
            synchronized(this) {
                field = value
                notified = false
            }
        }

    fun report(stage: KumiNativeProfileFailureStage, message: String): Boolean {
        val target = synchronized(this) {
            if (notified) null else listener?.also { notified = true }
        }
        target ?: return false
        target.onFailure(stage, message)
        return true
    }
}

public inline fun <T> kumiProfileDraw(operation: () -> T): T {
    val startNs = System.nanoTime()
    return try {
        operation()
    } finally {
        val recorder = KumiNativeProfileRecorder.current
        if (recorder?.recordDraw(startNs, System.nanoTime() - startNs) ==
            KumiNativeProfileSampleResult.TERMINAL && recorder.drawSampleOverflowCount > 0
        ) {
            KumiNativeProfileFailureChannel.report(
                KumiNativeProfileFailureStage.SAMPLE_OVERFLOW,
                "draw sample buffer overflowed",
            )
        }
    }
}

public inline fun kumiProfileViewDraw(operation: () -> Unit) {
    try {
        kumiProfileDraw(operation)
    } catch (error: Throwable) {
        val recorder = KumiNativeProfileRecorder.current
        val stage = if (recorder != null &&
            (recorder.drawSampleOverflowCount > 0 || recorder.visibleLookupSampleOverflowCount > 0)
        ) {
            KumiNativeProfileFailureStage.SAMPLE_OVERFLOW
        } else {
            KumiNativeProfileFailureStage.DRAW
        }
        if (!KumiNativeProfileFailureChannel.report(
                stage,
                error.message ?: error.javaClass.simpleName,
            )
        ) {
            throw error
        }
    }
}

public inline fun <T> kumiProfileVisibleLookup(operation: () -> T): T = operation()

public inline fun <T> kumiProfileCoreRelayout(operation: () -> T): T {
    KumiNativeProfileRecorder.current?.recordCoreRelayoutAttempt()
    return operation()
}

public inline fun <T> kumiProfileHostShapeRun(operation: () -> T): T {
    KumiNativeProfileRecorder.current?.recordHostShaperInvocation()
    return operation()
}

public inline fun <T> kumiProfileDrawTextRun(operation: () -> T): T = operation()

public inline fun <T> kumiProfileDrawImage(operation: () -> T): T {
    KumiNativeProfileRecorder.current?.recordImageDraw()
    return operation()
}

public inline fun <T> kumiProfileAccessibilityAccessor(operation: () -> T): T = operation()

public inline fun <T> kumiProfileAccessibilityExtraction(operation: () -> T): T {
    KumiNativeProfileRecorder.current?.recordAccessibilityExtractionAttempt()
    return operation()
}

public inline fun <T> kumiProfileAccessibilityCacheUpdate(operation: () -> T): T = operation()

public inline fun <T> kumiProfileViewportUpdate(operation: () -> T): T = operation()

public inline fun kumiProfilePrepareLayout(layoutHandle: Long) {
    KumiNativeProfileRecorder.current?.let { recorder ->
        KumiNativeProfileClock.nativePrepareProfileRecorder(layoutHandle, recorder)
    }
}

/**
 * Android's System.nanoTime and native CLOCK_MONOTONIC are elapsed realtime clocks with the
 * same boot-relative time base. The profile JNI entry uses this shared domain for sample offsets.
 */
object KumiNativeProfileClock {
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
