package dev.kumi.aozora

import android.content.ClipboardManager
import android.content.Intent
import android.os.SystemClock
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import dev.kumi.KumiSelectionView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SelectionTest {
    @Test
    fun dragAcrossSectionsAndCopyInReadingOrder() {
        val runner = InstrumentationRegistry.getInstrumentation()
        val context = runner.targetContext
        val intent = Intent(context, LibraryActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val activity = runner.startActivitySync(intent)
        try {
            val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
            val density = context.resources.displayMetrics.density
            val parts = listOf("風", "海").map { "<html><body><p>${it.repeat(1200)}</p></body></html>" }
            val width = (300 * density).toInt()
            val height = (440 * density).toInt()
            for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
                val values = catalog.presets.first().second +
                    ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
                val extent = (if (vertical) width else height) / density
                val style = catalog.style(values, extent).copy(pageExtent = if (paged) extent else null)
                val format = BookViewport.Format(width, height, density, vertical, paged, style)
                val layout = format.measure(parts)
                lateinit var book: BookViewport
                lateinit var selection: KumiSelectionView
                runner.runOnMainSync {
                    book = BookViewport(activity)
                    activity.setContentView(book, android.view.ViewGroup.LayoutParams(width, height))
                    book.install(parts, format, layout, null)
                    selection = book.getChildAt(book.childCount - 1) as KumiSelectionView
                }
                runner.waitForIdleSync()
                for (forward in listOf(true, false)) {
                    val boundary = layout.stopAt(layout.starts[1])
                    val start = if (!forward) boundary else boundary - if (paged) 1 else layout.extent
                    runner.runOnMainSync { book.jump(start) }
                    val down = SystemClock.uptimeMillis()
                    fun touch(action: Int, x: Float, y: Float) = runner.runOnMainSync {
                        val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, width * x, height * y, 0)
                        book.dispatchTouchEvent(event)
                        event.recycle()
                    }
                    // 最終ページは途中で本文が終わるので、先頭の行・列を長押しする。
                    touch(MotionEvent.ACTION_DOWN, if (vertical) 0.95f else 0.10f, if (vertical) 0.1f else 0.04f)
                    SystemClock.sleep(ViewConfiguration.getLongPressTimeout() + 260L)
                    val x = if (vertical || paged) (if (vertical == forward) 0.01f else 0.99f) else 0.5f
                    val y = if (vertical || paged) 0.5f else if (forward) 0.99f else 0.01f
                    touch(MotionEvent.ACTION_MOVE, x, y)
                    SystemClock.sleep(800)
                    touch(MotionEvent.ACTION_UP, x, y)
                    var stop = 0
                    runner.runOnMainSync {
                        stop = book.currentStop
                        val label = "vertical=$vertical paged=$paged forward=$forward stop=$stop start=$start"
                        assertTrue(label, if (forward) stop > start else stop < start)
                        val text = selection.selectedText.orEmpty()
                        assertTrue(label + " " + text.take(16), Regex("風+\\n海+").matches(text))
                        val widget = selection.getChildAt(0) as TextView
                        assertTrue(widget.onTextContextMenuItem(android.R.id.copy))
                        val clipboard = activity.getSystemService(ClipboardManager::class.java)
                        assertEquals(text, clipboard.primaryClip?.getItemAt(0)?.text?.toString())
                        assertEquals(null, selection.selectedText)
                    }
                    SystemClock.sleep(120)
                    runner.runOnMainSync { assertEquals(stop, book.currentStop) }
                }
            }
        } finally {
            runner.runOnMainSync { activity.finish() }
        }
    }
}
