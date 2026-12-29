package dev.pine.sample

import android.graphics.PointF

const val ACTION_LINK = 1
const val ACTION_NOTE = 2

data class NativeAction(
    val sourceGeneration: ULong,
    val documentVersion: ULong,
    val actionId: ULong,
    val sectionId: UInt,
    val sourceStart: UInt,
    val sourceEnd: UInt,
    val kind: Kind,
) {
    sealed class Kind {
        data class Link(val target: String) : Kind()
        data class Note(val id: String) : Kind()
    }
}

internal data class NativeResolvedAction(
    val action: NativeAction,
    val layoutGeneration: ULong,
)

internal class CheckedULongCounter(
    initial: ULong = 0uL,
) {
    var value: ULong = initial
        private set

    var exhausted: Boolean = false
        private set

    fun advance(): ULong? {
        if (exhausted || value == ULong.MAX_VALUE) {
            exhausted = true
            return null
        }
        value += 1uL
        return value
    }
}

internal enum class NativeContentCoordinateMode {
    DocumentChild,
    ViewportTranslated,
}

internal fun nativeDocumentPoint(
    localPoint: PointF,
    viewportOrigin: PointF,
    mode: NativeContentCoordinateMode,
): PointF = when (mode) {
    NativeContentCoordinateMode.DocumentChild -> PointF(localPoint.x, localPoint.y)
    NativeContentCoordinateMode.ViewportTranslated -> PointF(
        localPoint.x + viewportOrigin.x,
        localPoint.y + viewportOrigin.y,
    )
}

fun PineNativeRendererSample.nativeActionFromJni(
    sourceGenerationBits: Long,
    documentVersionBits: Long,
    actionIdBits: Long,
    sectionIdBits: Int,
    sourceStartBits: Int,
    sourceEndBits: Int,
    actionKind: Int,
    payload: String,
): NativeAction {
    val kind = when (actionKind) {
        ACTION_LINK -> NativeAction.Kind.Link(payload)
        ACTION_NOTE -> NativeAction.Kind.Note(payload)
        else -> throw IllegalArgumentException("unknown native action kind: $actionKind")
    }
    return NativeAction(
        sourceGeneration = sourceGenerationBits.toULong(),
        documentVersion = documentVersionBits.toULong(),
        actionId = actionIdBits.toULong(),
        sectionId = sectionIdBits.toUInt(),
        sourceStart = sourceStartBits.toUInt(),
        sourceEnd = sourceEndBits.toUInt(),
        kind = kind,
    )
}
