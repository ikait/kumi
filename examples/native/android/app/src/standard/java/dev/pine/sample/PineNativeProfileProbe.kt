@file:JvmName("PineNativeProfileProbe")

package dev.pine.sample

public inline fun <T> pineProfileDraw(operation: () -> T): T = operation()

public inline fun pineProfileViewDraw(operation: () -> Unit) = operation()

public inline fun <T> pineProfileVisibleLookup(operation: () -> T): T = operation()

public inline fun <T> pineProfileCoreRelayout(operation: () -> T): T = operation()

public inline fun <T> pineProfileHostShapeRun(operation: () -> T): T = operation()

public inline fun <T> pineProfileDrawTextRun(operation: () -> T): T = operation()

public inline fun <T> pineProfileDrawImage(operation: () -> T): T = operation()

public inline fun <T> pineProfileAccessibilityAccessor(operation: () -> T): T = operation()

public inline fun <T> pineProfileAccessibilityExtraction(operation: () -> T): T = operation()

public inline fun <T> pineProfileAccessibilityCacheUpdate(operation: () -> T): T = operation()

public inline fun <T> pineProfileViewportUpdate(operation: () -> T): T = operation()

public inline fun pineProfilePrepareLayout(layoutHandle: Long) = Unit
