package dev.pine.aozora

import android.content.Intent
import android.graphics.PointF
import android.os.SystemClock
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.core.app.ActivityScenario
import dev.pine.PineDocument
import dev.pine.PinePosition
import dev.pine.PineTextView
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** 期待値は examples/aozora/tests/search.json にあり、iOS のテストと共有する。 */
class SearchTest : ReaderTest() {
    private val fixture = JSONObject(runner.context.assets.open("search.json").bufferedReader().use { it.readText() })
    private fun JSONObject.ints(name: String) = getJSONArray(name).let { list -> (0 until list.length()).map(list::getInt) }

    @Test
    fun sharedCases() {
        val long = "本".repeat(4000)
        val gaiji = JSONObject(context.assets.open("gaiji.json").bufferedReader().use { it.readText() })
        for (item in fixture.getJSONArray("cases").objects()) {
            val name = item.getString("name")
            val body = item.getString("body").replace("{long}", long)
            val sections = parseBook("<body><div class=\"main_text\">$body</div></body>") {
                gaiji.optString(it).ifEmpty { null }
            }.sections
            val expected = item.getJSONArray("sections")
            assertEquals(name, (0 until expected.length()).map { expected.getString(it).replace("{long}", long) }, sections)
            val index = SearchIndex(sections)
            val matches = index.find(item.getString("query"))
            val answers = item.getJSONArray("matches").objects()
            assertEquals(name, answers.map { BookRange(it.getInt("section"), it.getInt("start"), it.getInt("end")) },
                matches.map { it.range })
            assertEquals(name, answers.map { it.getString("excerpt") }, matches.map {
                val (text, range) = index.excerpt(it)
                text.substring(0, range.first) + "[" + text.substring(range) + "]" + text.substring(range.last + 1)
            })
        }
    }

    @Test
    fun bundledBook() {
        val catalog = Book.catalog(context)
        for (item in fixture.getJSONArray("books").objects()) {
            val query = item.getString("query")
            val index = SearchIndex(catalog.first { it.id == item.getString("id") }.load(context).sections)
            val matches = index.find(query)
            assertEquals(query, item.getInt("count"), matches.size)
            fun values(match: SearchMatch) = match.range.run { listOf(section, start, end) }
            assertEquals(query, item.ints("first"), values(matches.first()))
            assertEquals(query, item.ints("last"), values(matches.last()))
            assertTrue(index.progress(matches.first()) < index.progress(matches.last()))
        }
    }

    @Test
    fun newQueryCancelsPreviousSearch() {
        val sections = Book.catalog(context).first { it.id == "773" }.load(context).sections
        val search = BookSearch(sections) { runner.targetContext.mainExecutorCompat(it) }
        val done = CountDownLatch(1)
        val answers = AtomicReference(emptyList<String>())
        try {
            runner.runOnMainSync {
                for (query in listOf("先", "先生", "奥さん")) search.start(query) { result ->
                    answers.set(answers.get() + result.getOrThrow().query)
                    done.countDown()
                }
            }
            assertTrue(done.await(20, TimeUnit.SECONDS))
            runner.waitForIdleSync()
            assertEquals(listOf("奥さん"), answers.get())
        } finally { search.close() }
        Thread.currentThread().interrupt()
        assertThrows(InterruptedException::class.java) { SearchIndex(sections) }
        assertTrue(Thread.interrupted())
    }

    private fun android.content.Context.mainExecutorCompat(action: () -> Unit) {
        android.os.Handler(mainLooper).post(action)
    }

    @Test
    fun jumpAndMarkInEveryMode() {
        // 文字参照のある段落は全行の原文範囲が同じになる。ルビと合わせて、それでも正しい行に印が付くことを調べる。
        val filler = "静かな海辺の道を歩いた。".repeat(160)
        val book = parseBook("""
            <body><div class="main_text">$filler<br/>${filler}A&amp;B$filler<ruby>始発<rt>しはつ</rt></ruby>の傘$filler
            <br/>$filler<br/>$filler<br/>𠮷始発の傘$filler</div></body>
        """)
        val index = SearchIndex(book.sections)
        val matches = index.find("始発の傘")
        assertEquals(2, matches.size)
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val note = "vertical=$vertical paged=$paged"
            val values = catalog.presets.first().second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 850 else 1500) / density
            val style = catalog.style(values, extent).copy(pageExtent = if (paged) extent else null)
            val format = BookViewport.Format(930, 1500, density, vertical, paged, style, sideInset = 40)
            val layout = format.measure(book.sections)
            runner.runOnMainSync {
                val view = BookViewport(context)
                view.layout(0, 0, 930, 1500)
                view.install(book.sections, format, layout, null)
                view.jump(if (paged) 1 else 500)
                val origin = requireNotNull(view.position)
                val stop = view.currentStop
                for (match in matches) {
                    view.found = match.range
                    view.jump(match.range)
                    assertTrue(note, view.showsFound)
                    val text = (0 until view.childCount).map(view::getChildAt).filterIsInstance<PineTextView>()
                        .first { it.position?.chapter == match.range.section.toString() }
                    val rects = text.textRects(match.range.start, match.range.end)
                    // 四文字分の長さなら、段落全体や行全体に印が付いていない。
                    val length = rects.sumOf { (if (vertical) it.height() else it.width()).toDouble() }
                    assertEquals(note, 4.0, length / (18 * density), 0.3)
                    val copy = PineTextView(context).apply {
                        this.style = style
                        show(book.sections[match.range.section], PineDocument.Format.XHTML, PinePosition("0"))
                        measure(View.MeasureSpec.makeMeasureSpec(format.textWidth, View.MeasureSpec.EXACTLY),
                            View.MeasureSpec.makeMeasureSpec(format.height, View.MeasureSpec.EXACTLY))
                        layout(0, 0, format.textWidth, format.height)
                    }
                    val selected = rects.joinToString("") { rect ->
                        copy.horizontalScrollView.scrollTo((rect.left - 200).toInt(), 0)
                        copy.scrollView.scrollTo(0, (rect.top - 200).toInt().coerceAtLeast(0))
                        val x = copy.horizontalScrollView.scrollX
                        val y = copy.scrollView.scrollY
                        val from = PointF(if (vertical) rect.centerX() - x else rect.left + 2 - x,
                            if (vertical) rect.top + 2 - y else rect.centerY() - y)
                        val to = PointF(if (vertical) rect.centerX() - x else rect.right - 2 - x,
                            if (vertical) rect.bottom - 2 - y else rect.centerY() - y)
                        assertTrue(note, copy.selectText(from, to))
                        copy.selectedText.orEmpty()
                    }
                    assertEquals(note, "始発の傘", selected)
                }
                view.found = null
                val start = index.character(origin.chapter.toInt(), origin.offset)
                view.jump(index.ranges(start until start + 40).first(), context = false)
                if (paged) assertEquals(note, stop, view.currentStop)
                else assertEquals(note, stop.toFloat(), view.currentStop.toFloat(), 60 * density)
            }
        }
    }

    @Test
    fun searchJumpRecreateAndReturn() {
        val book = Book.catalog(context).first { it.id == "773" }
        val prefs = context.getSharedPreferences("library", 0)
        prefs.edit().remove(book.key).remove("continuous").commit()
        val intent = Intent(context, ReaderActivity::class.java).putExtra("book", book.row)
        ActivityScenario.launch<ReaderActivity>(intent).use { scenario ->
            fun <T> body(read: (BookViewport) -> T): T {
                var value: T? = null
                scenario.onActivity { reader -> value = read(viewport(reader.root)) }
                @Suppress("UNCHECKED_CAST")
                return value as T
            }
            val height = waitLayout(scenario)
            body { it.jump(4) }
            val origin = body { it.position }
            body { it.performClick() }
            tap("本文を検索")
            val field = waitNode { it.className == "android.widget.EditText" }
            field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, android.os.Bundle().apply {
                putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, "zzz")
            })
            waitNode { it.text == "見つかりませんでした" }
            field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, android.os.Bundle().apply {
                putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, "ｋ")
            })
            waitNode { it.text == "411 件" }
            val row = waitNode { it.className == "android.widget.LinearLayout" && it.isClickable && it.childCount == 2 }
            row.performAction(AccessibilityNodeInfo.ACTION_CLICK)
            waitNode { it.contentDescription == "411件中1件目" }
            val found = body { it.found }
            // 検索のキーボードで本文を組み直さない。
            assertEquals(height, body { it.height })
            assertEquals(35, found?.section)
            waitUntil { body { pixels(it, R.color.found) } > 100 }
            tap("次の結果")
            waitNode { it.contentDescription == "411件中2件目" }
            assertNotEquals(found, body { it.found })

            // 画面の回転などで Activity が作り直されても、結果の移動と元の位置を引き継ぐ。
            scenario.recreate()
            waitNode { it.contentDescription == "411件中2件目" }
            waitUntil { body { it.visibility == View.VISIBLE && it.showsFound } }
            tap("検索前の位置に戻る")
            waitUntil { body { it.found == null } }
            assertEquals(origin, body { it.position })
            assertEquals(0, body { pixels(it, R.color.found) })
            assertFalse(nodes().any { it.contentDescription == "検索前の位置に戻る" })
        }
    }

    /** 検索中に端末の文字サイズを変えても、検索前のページに戻れる。 */
    @Test
    fun returnAfterSystemTextSizeChange() {
        val book = Book.catalog(context).first { it.id == "773" }
        val prefs = context.getSharedPreferences("library", 0)
        val catalog = ReadingStyle(context, prefs)
        val previous = catalog.restore()
        val scale = context.resources.configuration.fontScale
        fun select(value: Float) = runner.uiAutomation.executeShellCommand("settings put system font_scale $value").close()
        try {
            select(1f)
            waitUntil { context.resources.configuration.fontScale == 1f }
            catalog.save(catalog.applying(catalog.presets.first().second, mapOf("system-text-size" to "on")))
            for (returnsEnlarged in listOf(true, false)) {
                prefs.edit().remove(book.key).remove("continuous").commit()
                val intent = Intent(context, ReaderActivity::class.java).putExtra("book", book.row)
                ActivityScenario.launch<ReaderActivity>(intent).use { scenario ->
                    fun <T> body(read: (BookViewport) -> T): T {
                        var value: T? = null
                        scenario.onActivity { reader -> value = read(viewport(reader.root)) }
                        @Suppress("UNCHECKED_CAST")
                        return value as T
                    }
                    fun lastStop() = body { view ->
                        if (view.visibility != View.VISIBLE || view.position == null) return@body 0
                        val stop = view.currentStop
                        view.jump(100_000)
                        view.currentStop.also { view.jump(stop) }
                    }
                    var count = 0
                    var since = SystemClock.uptimeMillis()
                    fun settle(changed: (Int) -> Boolean) = waitUntil {
                        val now = lastStop()
                        if (now != count) { count = now; since = SystemClock.uptimeMillis() }
                        now > 0 && changed(now) && SystemClock.uptimeMillis() - since > 1500
                    }
                    settle { true }
                    val normal = count
                    body { it.jump(4) }
                    val origin = body { requireNotNull(it.position) }
                    body { it.performClick() }
                    tap("本文を検索")
                    waitNode { it.className == "android.widget.EditText" }.performAction(
                        AccessibilityNodeInfo.ACTION_SET_TEXT, android.os.Bundle().apply {
                            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, "ｋ")
                        })
                    waitNode { it.text == "411 件" }
                    waitNode { it.className == "android.widget.LinearLayout" && it.isClickable && it.childCount == 2 }
                        .performAction(AccessibilityNodeInfo.ACTION_CLICK)
                    waitNode { it.contentDescription == "411件中1件目" }

                    select(2f)
                    settle { it > normal * 3 / 2 }
                    waitNode { it.contentDescription == "411件中1件目" }
                    waitUntil { body { it.showsFound } }
                    if (returnsEnlarged) {
                        tap("検索前の位置に戻る")
                        waitUntil { body { it.found == null } }
                        val shown = body { requireNotNull(it.position) }
                        assertEquals(origin.chapter, shown.chapter)
                        assertTrue("$origin $shown", shown.offset in origin.offset - 400..origin.offset)
                    }
                    select(1f)
                    settle { it == normal }
                    if (!returnsEnlarged) {
                        waitNode { it.contentDescription == "411件中1件目" }
                        waitUntil { body { it.showsFound } }
                        tap("検索前の位置に戻る")
                        waitUntil { body { it.found == null } }
                    }
                    assertEquals("拡大中に戻る=$returnsEnlarged", 4, body { it.currentStop })
                    assertEquals(origin, body { it.position })
                }
            }
        } finally {
            select(scale)
            catalog.save(previous)
            prefs.edit().remove(book.key).commit()
        }
    }
}
