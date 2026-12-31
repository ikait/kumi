@file:JvmName("KumiNativeProfileProbe")

package dev.kumi.sample

public inline fun <T> kumiProfileDraw(operation: () -> T): T = operation()

public inline fun kumiProfileViewDraw(operation: () -> Unit) = operation()

public inline fun <T> kumiProfileVisibleLookup(operation: () -> T): T = operation()

public inline fun <T> kumiProfileCoreRelayout(operation: () -> T): T = operation()

public inline fun <T> kumiProfileHostShapeRun(operation: () -> T): T = operation()

public inline fun <T> kumiProfileDrawTextRun(operation: () -> T): T = operation()

public inline fun <T> kumiProfileDrawImage(operation: () -> T): T = operation()

public inline fun <T> kumiProfileAccessibilityAccessor(operation: () -> T): T = operation()

public inline fun <T> kumiProfileAccessibilityExtraction(operation: () -> T): T = operation()

public inline fun <T> kumiProfileAccessibilityCacheUpdate(operation: () -> T): T = operation()

public inline fun <T> kumiProfileViewportUpdate(operation: () -> T): T = operation()

public inline fun kumiProfilePrepareLayout(layoutHandle: Long) = Unit
