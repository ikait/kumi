package dev.kumi.sample

import android.content.Intent
import android.view.View
import android.view.WindowInsets
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ReaderToolsTest {
    @Test
    fun restoresCustomSettingsAfterPresetAndPreservesParagraphs() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val catalog = ReaderCatalog(context)
        val preferences = ReaderPreferences(context, catalog, "reader-test")
        val custom = catalog.options(org.json.JSONObject(mapOf(
            "font-family" to "sans-serif", "font-weight" to "700", "font-size" to "19",
            "letter-spacing" to "0.05", "text-align" to "justify", "text-indent" to "1",
            "line-break" to "strict", "--kumi-mixed-spacing" to "0.25", "paragraphRows" to "2",
            "--kumi-ruby-scale" to "0.625", "--kumi-ruby-gap" to "0.125",
            "panes" to "2", "copies" to "10", "speed" to "120",
        )))
        preferences.save(custom)
        assertEquals(19f * 1.8125f, custom.pitch)
        assertEquals(custom, preferences.restore())
        assertEquals(catalog.options(), catalog.decode("""{"font-size":"99","unknown":"bad"}"""))
        assertEquals(catalog.options(), catalog.decode("invalid"))
        val story = context.assets.open("chapter.xhtml").bufferedReader().use { it.readText() }
        val plain = story.replace(Regex("<rt>.*?</rt>|<[^>]+>|[\\r\\n]"), "")
        ActivityScenario.launch(KumiNativeDemoActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                val reader = activity.surface
                catalog.presets.forEachIndexed { index, preset ->
                    val selected = ReaderOptions(custom.values + preset.options.typography)
                    preferences.save(selected)
                    assertEquals(index, catalog.presetIndex(selected))
                    assertEquals(2, selected.panes)
                    assertEquals(10, selected.count)
                    assertEquals(120, selected.speed)
                    assertEquals(selected, preferences.restore())
                    assertEquals(custom, preferences.restore(custom = true))
                    reader.configure(selected.source(story), selected, 0)
                    assertEquals(1000, reader.book!!.length)
                    assertEquals(preset.name != "Web記事", selected.vertical)
                }
                for (mode in listOf("horizontal-tb", "vertical-rl")) {
                    val options = ReaderOptions(custom.values + ("writing-mode" to mode))
                    reader.configure(options.source(story), options, 0)
                    val chapter = reader.book!!
                    assertTrue((0 until chapter.lineCount).any { chapter.lineText(it).isEmpty() })
                    val copied = chapter.text(0 until 1000)
                    assertEquals(plain, copied.replace("\n", ""))
                    assertTrue(!copied.contains("\n\n"))
                }
            }
        }
    }

    @Test
    fun longSectionsKeepExactLengthAndDirection() {
        val story = InstrumentationRegistry.getInstrumentation().targetContext.assets
            .open("chapter.xhtml").bufferedReader().use { it.readText() }
        for ((index, count) in listOf(10, 100, 1000).withIndex()) {
            val catalog = ReaderCatalog(InstrumentationRegistry.getInstrumentation().targetContext)
            val options = catalog.options(org.json.JSONObject(mapOf(
                "writing-mode" to "vertical-rl", "font-size" to "24", "line-height" to "2.0",
                "copies" to count.toString(), "speed" to "240")))
            assertEquals(count, options.count)
            assertEquals(240, options.speed)
            val last = options.source(story)
            assertTrue(last.contains("writing-mode:vertical-rl"))
            assertTrue(last.contains("font-size:24"))
            assertTrue(last.contains("line-height:2.0"))
            assertEquals(1000, last.replace(Regex("<rt>.*?</rt>|<[^>]+>|[\\r\\n]"), "").length)
        }
    }

    @Test
    fun keepsTextAcrossReflowPagesAndChapterBoundaries() {
        val story = InstrumentationRegistry.getInstrumentation().targetContext.assets
            .open("chapter.xhtml").bufferedReader().use { it.readText() }
        val plain = story.replace(Regex("<rt>.*?</rt>|<[^>]+>|[\\r\\n]"), "")
        ActivityScenario.launch(KumiNativeDemoActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                val reader = activity.surface
                val density = activity.resources.displayMetrics.density
                val width = reader.width / density
                if (android.os.Build.VERSION.SDK_INT >= 30) {
                    val bars = reader.rootWindowInsets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                    val location = IntArray(2)
                    reader.getLocationInWindow(location)
                    assertEquals(bars.left, location[0])
                    assertEquals(reader.rootView.width - bars.right, location[0] + reader.width)
                }
                for (direction in 0..1) for (mode in 0..2) {
                    val options = reader.catalog.options(org.json.JSONObject(mapOf(
                        "writing-mode" to if (direction == 0) "horizontal-tb" else "vertical-rl",
                        "font-size" to listOf("16", "20", "24")[mode],
                        "line-height" to listOf("1.5", "1.75", "2.0")[mode],
                        "copies" to "1000", "panes" to mode.toString())))
                    val before = reader.anchor
                    reader.configure(options.source(story), options, before)
                    val book = reader.book!!
                    assertEquals(1000, book.length)
                    assertEquals(book.lineCount * 1000, book.totalLines)
                    assertEquals(plain, book.text(0 until 1000).replace("\n", ""))
                    assertEquals(plain.takeLast(2) + "\n" + plain.take(2), book.text(998..1001))
                    assertTrue(reader.anchor <= before)
                    assertTrue(before - reader.anchor < 1000)
                    for (stop in listOf(0, reader.lastStop / 2, reader.lastStop)) {
                        val preview = reader.preview(stop)
                        reader.jump(stop)
                        assertEquals(stop, reader.currentStop)
                        assertEquals(preview, reader.indicator)
                    }
                    assertEquals(reader.limit, reader.distance)
                    reader.seek(0f)
                    assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_YES, reader.importantForAccessibility)
                    assertTrue(reader.isImportantForAccessibility)
                    val node = reader.createAccessibilityNodeInfo()
                    assertTrue(node.text.contains("始発"))
                    assertTrue(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD in node.actionList)
                    assertTrue(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD !in node.actionList)
                    assertTrue(reader.performAccessibilityAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD, null))
                    assertTrue(reader.distance > 0f)
                    assertTrue(reader.performAccessibilityAction(AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD, null))
                    assertEquals(0f, reader.distance)
                    if (direction == 1 && mode == 0) {
                        assertEquals(width - 48f, book.width, 1f / density)
                        reader.select(width - 23f, 10f, true)
                        assertTrue(reader.selection == null)
                        reader.seek(3.5f * options.pitch)
                        assertEquals(book.offset(3), reader.anchor)
                        for (x in listOf(1f, width - 1f)) {
                            reader.select(x, 10f, true)
                            assertTrue(reader.selection != null)
                            reader.clearSelection()
                        }
                        reader.seek(reader.limit)
                        reader.select(23f, 10f, true)
                        assertTrue(reader.selection == null)
                        reader.select(25f, 10f, true)
                        assertTrue(reader.selection != null)
                        reader.clearSelection()
                        reader.seek(0f)
                    }
                    reader.select(if (direction == 0) 34f else width - 34f, 10f, true)
                    val text = book.text(reader.selection!!)
                    assertTrue(text.isNotEmpty() && plain.startsWith(text) && !text.contains("みお"))
                    reader.draw(android.graphics.Canvas(android.graphics.Bitmap.createBitmap(
                        30, 30, android.graphics.Bitmap.Config.ARGB_8888)))
                    reader.clearSelection()
                    reader.seek(reader.limit)
                    assertTrue(reader.createAccessibilityNodeInfo().text.contains("渡っていく"))
                    assertTrue(!reader.performAccessibilityAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD, null))
                    assertTrue(reader.anchor >= 998000)
                    reader.step(1)
                    assertEquals(reader.limit, reader.distance)
                    reader.seek(if (mode == 0) (book.lineCount * 500 + 7) * options.pitch else 0f)
                }
            }
        }
    }

    @Test
    fun readerRendersBeforePlaybackAndCanToggleMetrics() {
        for (vertical in listOf(false, true)) {
            val intent = Intent(ApplicationProvider.getApplicationContext(), KumiNativeDemoActivity::class.java)
                .putExtra(KumiNativeDemoActivity.VERTICAL_DEMO_EXTRA, vertical)
            ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
                InstrumentationRegistry.getInstrumentation().waitForIdleSync()
                scenario.onActivity { activity ->
                    val text = activity.surface
                    assertTrue(text.width > 0 && text.height > 0 && text.book!!.length > 0)
                    val buttons = mutableListOf<Button>()
                    fun inspect(view: View) {
                        if (view is Button) buttons.add(view)
                        if (view is ViewGroup) repeat(view.childCount) { inspect(view.getChildAt(it)) }
                    }
                    inspect(activity.window.decorView)
                    assertTrue(buttons.any { it.text == "設定" })
                    val meter = buttons.single { it.text == "計測" }
                    meter.performClick()
                    assertEquals("隠す", meter.text.toString())
                    meter.performClick()
                    assertEquals("計測", meter.text.toString())
                }
            }
        }
    }
}
