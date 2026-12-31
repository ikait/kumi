package dev.kumi.aozora

import android.content.Intent
import android.view.View
import android.view.ViewGroup
import android.widget.SeekBar
import android.widget.TextClock
import android.widget.TextView
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReaderActivityTest {
    @Test
    fun controlsToggleTogetherWithoutResizingText() {
        val runner = InstrumentationRegistry.getInstrumentation()
        val context = runner.targetContext
        val book = Book.catalog(context).first { it.id == "773" }
        val intent = Intent(context, ReaderActivity::class.java).putExtra("book", book.row)
        ActivityScenario.launch<ReaderActivity>(intent).use { scenario ->
            var height = 0
            for (show in listOf(false, true, false)) {
                runner.waitForIdleSync()
                scenario.onActivity { reader ->
                    val views = reader.root.descendants().toList()
                    val body = views.filterIsInstance<BookViewport>().single()
                    val clock = views.filterIsInstance<TextClock>().single()
                    val slider = views.filterIsInstance<SeekBar>().single()
                    val labels = views.filterIsInstance<TextView>()
                    assertEquals(!show, clock.isShown)
                    assertEquals(show, slider.isShown)
                    assertEquals(show, labels.single { it.text == "表示設定" }.isShown)
                    assertEquals(show, labels.single { it.text == "横書き" }.isShown)
                    assertFalse(views.any { it.contentDescription in listOf("次のページ", "前のページ") })
                    assertTrue(body.height > 0)
                    if (height == 0) height = body.height
                    assertEquals(height, body.height)
                    body.performClick()
                }
            }
        }
    }

    private fun ViewGroup.descendants(): Sequence<View> = sequence {
        for (i in 0 until childCount) {
            val child = getChildAt(i)
            yield(child)
            if (child is ViewGroup) yieldAll(child.descendants())
        }
    }
}
