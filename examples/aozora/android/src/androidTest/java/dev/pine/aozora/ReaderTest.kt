package dev.pine.aozora

import android.accessibilityservice.AccessibilityServiceInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue

/** 読書画面を操作するテストで共通に使う処理。 */
abstract class ReaderTest {
    protected val runner = InstrumentationRegistry.getInstrumentation()
    protected val context = runner.targetContext

    init {
        runner.uiAutomation.serviceInfo = runner.uiAutomation.serviceInfo.apply {
            flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        }
    }

    protected fun JSONArray.objects(): List<JSONObject> = (0 until length()).map(::getJSONObject)

    /** 起動直後はシステムバーの状態が決まって本文の高さが変わることがあるので、寸法が落ち着くまで待つ。 */
    protected fun waitLayout(scenario: ActivityScenario<ReaderActivity>): Int {
        var height = 0
        var since = SystemClock.uptimeMillis()
        waitUntil {
            var now = 0
            scenario.onActivity { reader ->
                viewport(reader.root).let { if (it.position != null && it.visibility == View.VISIBLE) now = it.height }
            }
            if (now != height) { height = now; since = SystemClock.uptimeMillis() }
            height > 0 && SystemClock.uptimeMillis() - since > 1500
        }
        return height
    }

    protected fun viewport(root: android.view.ViewGroup): BookViewport {
        fun search(view: View): BookViewport? = view as? BookViewport ?: (view as? android.view.ViewGroup)?.let { group ->
            (0 until group.childCount).firstNotNullOfOrNull { search(group.getChildAt(it)) }
        }
        return requireNotNull(search(root))
    }

    protected fun pixels(view: BookViewport, color: Int): Int {
        val image = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        image.eraseColor(Color.WHITE)
        view.draw(Canvas(image))
        val pixels = IntArray(image.width * image.height)
        image.getPixels(pixels, 0, image.width, 0, 0, image.width, image.height)
        return pixels.count { it == view.context.getColor(color) }
    }

    protected fun nodes(): List<AccessibilityNodeInfo> {
        fun all(node: AccessibilityNodeInfo): List<AccessibilityNodeInfo> =
            listOf(node) + (0 until node.childCount).mapNotNull(node::getChild).flatMap(::all)
        // 選択メニューは別のウィンドウに表示される。
        return runner.uiAutomation.windows.mapNotNull { it.root }.flatMap(::all)
    }

    protected fun waitNode(match: (AccessibilityNodeInfo) -> Boolean): AccessibilityNodeInfo {
        var node: AccessibilityNodeInfo? = null
        waitUntil { nodes().firstOrNull(match).also { node = it } != null }
        return requireNotNull(node)
    }

    protected fun tap(name: String) = assertTrue(name,
        waitNode { it.contentDescription == name && it.isEnabled }.performAction(AccessibilityNodeInfo.ACTION_CLICK))

    protected fun waitUntil(condition: () -> Boolean) {
        val end = SystemClock.uptimeMillis() + 30_000
        while (!condition()) {
            assertTrue("時間切れ", SystemClock.uptimeMillis() < end)
            SystemClock.sleep(100)
        }
    }
}
