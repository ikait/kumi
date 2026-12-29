package dev.pine.sample

import android.app.Activity

object PineNativeProfileLaunch {
    fun start(activity: Activity, scrollView: PineNativeScrollView) = Unit

    fun layout(activity: Activity, operation: () -> Unit) = operation()

    fun interrupt(activity: Activity) = Unit

    fun stop(activity: Activity) = Unit
}
