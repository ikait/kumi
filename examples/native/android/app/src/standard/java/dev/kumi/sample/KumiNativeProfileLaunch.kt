package dev.kumi.sample

import android.app.Activity

object KumiNativeProfileLaunch {
    fun start(activity: Activity, scrollView: KumiNativeScrollView) = Unit

    fun layout(activity: Activity, operation: () -> Unit) = operation()

    fun interrupt(activity: Activity) = Unit

    fun stop(activity: Activity) = Unit
}
