package dev.kumi.aozora

import android.content.Intent
import android.graphics.PointF
import android.os.Bundle
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.core.app.ActivityScenario
import dev.kumi.KumiPosition
import dev.kumi.KumiTextView
import java.io.File
import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** 期待値は examples/aozora/tests/annotations.json にあり、iOS のテストと共有する。 */
class AnnotationTest : ReaderTest() {
    private val fixture = JSONObject(runner.context.assets.open("annotations.json").bufferedReader().use { it.readText() })
    private val folder = File(context.cacheDir, "annotation-test")
    private val saved = File(context.filesDir, "annotations")
    private val sample = TextAnchor("1", 0, 1, 2, "雨", "", "。")
    private fun JSONArray.strings() = (0 until length()).map(::getString)
    private fun JSONArray.ranges() = (0 until length()).map {
        val value = getJSONArray(it)
        BookRange(value.getInt(0), value.getInt(1), value.getInt(2))
    }

    @After
    fun clean() {
        folder.setWritable(true)
        folder.deleteRecursively()
        saved.deleteRecursively()
    }

    @Test
    fun sharedAnchors() {
        for (item in fixture.getJSONArray("cases").objects()) {
            val name = item.getString("name")
            val old = SearchIndex(item.getJSONArray("before").strings())
            val anchor = old.anchor(requireNotNull(old.characters(item.getJSONArray("select").ranges())), "1")
            assertEquals(name, item.getString("quote"), anchor.quote)
            val new = SearchIndex(item.getJSONArray("after").strings())
            val found = new.locate(anchor, if (item.getBoolean("updated")) "2" else "1")?.let(new::ranges)
            assertEquals(name, if (item.isNull("expected")) null else item.getJSONArray("expected").ranges(), found)
        }
    }

    /** 挿絵で始まる画面に付けたしおりは、後の本文ではなく挿絵を指す。 */
    @Test
    fun sharedLeads() {
        for (item in fixture.getJSONArray("leads").objects()) {
            val name = item.getString("name")
            val old = SearchIndex(item.getJSONArray("before").strings())
            val new = SearchIndex(item.getJSONArray("after").strings())
            val lead = requireNotNull(old.lead(item.getInt("section"), item.getInt("offset")))
            val expected = item.getJSONArray("lead")
            assertEquals(name, (0 until expected.length()).map(expected::getInt), listOf(lead.range.first, lead.range.last + 1, lead.images))
            assertEquals(name, item.getJSONArray("parts").ranges(), old.parts(lead.range, lead.images))
            val anchor = old.anchor(lead.range, "1", lead.images)
            val found = requireNotNull(new.locate(anchor, "2"))
            assertEquals(name, item.getJSONArray("found").ranges(), new.parts(found, anchor.images))
        }
        assertNull(SearchIndex(listOf("<html><body></body></html>")).lead(0, 0))
    }

    @Test
    fun sharedFiles() {
        folder.mkdirs()
        fixture.getJSONArray("files").objects().forEachIndexed { index, item ->
            val name = item.getString("name")
            val content = item.getString("content")
            File(folder, "book$index.json").writeText(content)
            val store = AnnotationStore(folder, "book$index")
            assertEquals(name, item.getJSONArray("ids").strings(), store.items.map { it.id })
            assertEquals(name, item.getBoolean("damaged"), store.damaged)
            // 読めなかったデータは、新しいメモを保存したあとも元のまま残る。
            store.save(Annotation(Annotation.Kind.BOOKMARK, sample))
            val copies = folder.listFiles().orEmpty().filter { it.name.startsWith("book$index.damaged-") }
            assertEquals(name, if (item.getBoolean("damaged")) listOf(content) else emptyList(), copies.map { it.readText() })
            val reopened = AnnotationStore(folder, "book$index")
            assertEquals(name, store.items, reopened.items)
            assertFalse(name, reopened.damaged)
        }
    }

    @Test
    fun editDeleteAndFailedSave() {
        val store = AnnotationStore(folder, "1")
        val item = Annotation(Annotation.Kind.MARKER, sample, "残るメモ\n𠮷「二行目」")
        store.save(item.copy(note = ""))
        store.save(item)
        assertEquals(listOf(item), AnnotationStore(folder, "1").items)
        assertTrue(AnnotationStore(folder, "2").items.isEmpty())
        folder.setWritable(false)
        assertThrows(IOException::class.java) { store.save(item.copy(note = "保存できないメモ")) }
        assertThrows(IOException::class.java) { store.delete(setOf(item.id)) }
        folder.setWritable(true)
        assertEquals(listOf(item), store.items)
        assertEquals(listOf(item), AnnotationStore(folder, "1").items)
        store.delete(setOf(item.id))
        assertTrue(AnnotationStore(folder, "1").items.isEmpty())
    }

    @Test
    fun markersFollowTextInEveryMode() {
        val filler = "静かな海辺の道を歩いた。".repeat(160)
        val parts = parseBook("""
            <body><div class="main_text">$filler<br/>${filler}A&amp;B$filler<ruby>始発<rt>しはつ</rt></ruby>の傘$filler
            <br/>$filler<br/>$filler</div></body>
        """).sections
        val range = SearchIndex(parts).find("始発の傘").first().range
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        for ((width, height, size) in listOf(Triple(930, 1500, 18f), Triple(1500, 930, 26f)))
            for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
                val note = "$width vertical=$vertical paged=$paged"
                val values = catalog.presets.first().second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
                val extent = (if (vertical) width - 80 else height) / density
                val style = catalog.style(values, extent).copy(fontSize = size, pageExtent = if (paged) extent else null)
                val format = BookViewport.Format(width, height, density, vertical, paged, style, sideInset = 40)
                val layout = format.measure(parts)
                runner.runOnMainSync {
                    val view = BookViewport(context)
                    view.layout(0, 0, width, height)
                    view.install(parts, format, layout, null)
                    view.markers = listOf(BookViewport.Marker("m", range, true))
                    assertFalse(note, view.showsStart(range))
                    view.jump(range, context = false)
                    assertTrue(note, view.showsStart(range))
                    val text = (0 until view.childCount).map(view::getChildAt).filterIsInstance<KumiTextView>()
                        .first { it.position?.chapter == range.section.toString() }
                    val rects = text.textRects(range.start, range.end)
                    val length = rects.sumOf { (if (vertical) it.height() else it.width()).toDouble() }
                    assertEquals(note, 4.0, length / (size * density), 0.3)
                    assertTrue(note, pixels(view, R.color.marker) > 100)
                    assertTrue(note, pixels(view, R.color.note) > 20)
                    val x = rects.first().centerX() - text.horizontalScrollView.scrollX + text.x
                    val y = rects.first().centerY() - text.scrollView.scrollY + text.y
                    assertEquals(note, "m", view.markerAt(x, y))
                    val gap = 60 * density
                    assertNull(note, view.markerAt(if (vertical) x - gap else x, if (vertical) y else y + gap))
                }
            }
    }

    private val illustrated = "静かな海辺の道を歩いた。".repeat(60).let { filler -> """
        <body><div class="main_text">雨の$filler<br/><img width="300" height="400" src="fig1.png" alt="雨の図"/><br/>図の次に雨が降る。$filler<br/>
        値は<img width="19" height="18" src="fig2.png" alt="数式"/>となり雨がやむ。$filler<br/>
        <img width="200" height="200" src="fig3.png" alt="別の図"/><br/>最後に雨を待つ。$filler</div></body>
    """ }
    private val base = "https://www.aozora.gr.jp/cards/000001/files/1_2.html"

    /** 挿絵を代替テキストにしていた版と原文の長さが違っても、保存したしおりとマーカーは同じ言葉に付く。 */
    @Test
    fun anchorsKeepTextAroundIllustrations() {
        val old = parseBook(illustrated)
        val new = parseBook(illustrated, base)
        assertEquals(3, new.illustrations.values.sumOf { it.size })
        val oldIndex = SearchIndex(old.sections)
        val newIndex = SearchIndex(new.sections)
        assertTrue(oldIndex.count != newIndex.count)
        for (word in listOf("雨の静か", "図の次", "雨が降る", "となり雨", "最後に", "雨")) {
            // 代替テキストの中にしかない一致は除く。
            val before = oldIndex.find(word).map { it.range }.filter { range ->
                val source = old.sections[range.section]
                word != "雨" || !source.startsWith("雨の図", source.offsetByCodePoints(0, range.start))
            }
            val after = newIndex.find(word).map { it.range }
            assertTrue(word, before.isNotEmpty())
            assertEquals(word, before.size, after.size)
            for ((source, target) in before.zip(after)) {
                val anchor = oldIndex.anchor(requireNotNull(oldIndex.characters(listOf(source))), "1")
                AnnotationStore(folder, "1").save(Annotation(Annotation.Kind.MARKER, anchor, id = "m"))
                val saved = AnnotationStore(folder, "1").items.single()
                assertEquals(word, listOf(target), newIndex.locate(saved.anchor, "1")?.let(newIndex::ranges))
                // 読書位置で使う変換とも、範囲の両端が一致する。
                for ((from, to) in listOf(source.start to target.start, source.end - 1 to target.end - 1)) {
                    val position = old.bookmark(KumiPosition(source.section.toString(), from))
                    assertEquals(word, KumiPosition(target.section.toString(), to), new.restore(position))
                }
            }
        }
    }

    /** どの画面に付けたしおりも、保存して読み直すとその画面に出る。挿絵だけのページも含む。 */
    @Test
    fun bookmarksStayOnPagesOfIllustrations() {
        val filler = "静かな海辺の道を歩いた。".repeat(60)
        val book = parseBook("""
            <body><div class="main_text">$filler<br/><img width="1000" height="1800" src="fig1.png" alt="一"/><br/>
            <img width="1000" height="1800" src="fig2.png" alt="二"/><br/>図の次。$filler<br/>
            <img width="1000" height="1800" src="fig3.png" alt="終わり"/></div></body>
        """, base)
        val index = SearchIndex(book.sections)
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val values = catalog.presets.first().second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 850 else 1500) / density
            val style = catalog.style(values, extent).copy(fontSize = 18f, pageExtent = if (paged) extent else null)
            val format = BookViewport.Format(930, 1500, density, vertical, paged, style, sideInset = 40)
            val text = IllustratedText(book, format, IllustrationShapes())
            val layout = format.measure(text.sections, text.widths)
            runner.runOnMainSync {
                val view = BookViewport(context)
                view.layout(0, 0, 930, 1500)
                view.install(text.sections, format, layout, null)
                fun bookmark(): Pair<BookRange, Boolean> {
                    val position = requireNotNull(view.position)
                    val lead = requireNotNull(index.lead(position.chapter.toInt(), position.offset))
                    AnnotationStore(folder, "1").save(Annotation(Annotation.Kind.BOOKMARK, index.anchor(lead.range, "1", lead.images), id = "b"))
                    val anchor = AnnotationStore(folder, "1").items.single().anchor
                    val range = requireNotNull(index.locate(anchor, "1"))
                    return index.parts(range, anchor.images).first() to (lead.images != 0)
                }
                if (paged) {
                    val images = mutableSetOf<BookRange>()
                    for (stop in 0..layout.lastStop) {
                        val note = "vertical=$vertical stop=$stop"
                        view.jump(stop)
                        val (part, isImage) = bookmark()
                        if (isImage) images += part
                        assertTrue(note, view.showsStart(part))
                        view.jump(if (stop == 0) layout.lastStop else 0)
                        assertFalse(note, view.showsStart(part))
                        view.jump(part, context = false)
                        assertEquals(note, stop, view.currentStop)
                        assertTrue(note, view.showsStart(part))
                    }
                    assertEquals("挿絵で始まるページがある", 3, images.size)
                } else for (item in requireNotNull(book.illustrations[0])) {
                    val note = "vertical=$vertical ${item.alt}"
                    val target = BookRange(0, item.start, item.start + item.length)
                    view.jump(target, context = false)
                    assertTrue(note, view.showsStart(target))
                    // 作品の末尾では、挿絵を画面の先頭まで動かせないことがある。
                    if (view.currentStop < layout.lastStop) assertEquals(note, target, bookmark().first)
                }
                view.removeAllViews()
            }
        }
    }

    /** 挿絵の大きさが後から分かっても、取得できずに代替テキストになっても、印は同じ言葉に付き、ページも戻らない。 */
    @Test
    fun markersStayWhenIllustrationsChange() {
        val book = parseBook(illustrated, base)
        val images = book.illustrations.values.flatten()
        val index = SearchIndex(book.sections)
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        val shapes = listOf(IllustrationShapes(),
            IllustrationShapes(mapOf(images[0].url to ImageSize(300f, 90f)), setOf(images[1].url)))
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val values = catalog.presets.first().second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 850 else 1500) / density
            val style = catalog.style(values, extent).copy(fontSize = 18f, pageExtent = if (paged) extent else null)
            val format = BookViewport.Format(930, 1500, density, vertical, paged, style, sideInset = 40)
            for (shape in shapes) {
                val note = "vertical=$vertical paged=$paged missing=${shape.missing.size}"
                val text = IllustratedText(book, format, shape)
                val layout = format.measure(text.sections, text.widths)
                runner.runOnMainSync {
                    val view = BookViewport(context)
                    view.layout(0, 0, 930, 1500)
                    view.install(text.sections, format, layout, null)
                    for (word in listOf("雨が降る", "となり雨", "最後に雨")) {
                        val range = index.find(word).first().range
                        view.markers = listOf(BookViewport.Marker("m", range, false))
                        view.jump(range, context = false)
                        assertTrue("$note $word", view.showsStart(range))
                        val surface = (0 until view.childCount).map(view::getChildAt).filterIsInstance<KumiTextView>()
                            .first { it.position?.chapter == range.section.toString() }
                        val length = surface.textRects(range.start, range.end)
                            .sumOf { (if (vertical) it.height() else it.width()).toDouble() }
                        assertEquals("$note $word", 4.0, length / (18 * density), 0.3)
                    }
                    if (paged) for (stop in 0..layout.lastStop) {
                        view.jump(stop)
                        view.install(text.sections, format, layout, view.position)
                        assertEquals(note, stop, view.currentStop)
                    }
                    view.removeAllViews()
                }
            }
        }
    }

    @Test
    fun bookmarkAndNoteSurviveRestartAndModeChange() {
        saved.deleteRecursively()
        val book = Book.catalog(context).first { it.id == "127" }
        val prefs = context.getSharedPreferences("library", 0)
        fun open(continuous: Boolean, check: (ActivityScenario<ReaderActivity>) -> Unit) {
            prefs.edit().remove(book.key).putBoolean("continuous", continuous).commit()
            val intent = Intent(context, ReaderActivity::class.java).putExtra("book", book.row)
            ActivityScenario.launch<ReaderActivity>(intent).use { scenario ->
                waitLayout(scenario)
                check(scenario)
            }
        }
        try {
            open(false) { scenario ->
                tap("しおりを付ける")
                waitNode { it.contentDescription == "しおりを外す" }
                longPress(scenario, 5)
                choose("メモ")
                type("雨の場面")
                // 書きかけのメモは、画面の回転などで Activity が作り直されても残る。
                scenario.recreate()
                waitNode { it.className == "android.widget.EditText" && it.text?.toString() == "雨の場面" }
                // 破棄を確かめている間に作り直されても残る。
                choose("キャンセル")
                waitNode { it.text?.toString() == "変更を破棄しますか？" }
                scenario.recreate()
                waitNode { it.className == "android.widget.EditText" && it.text?.toString() == "雨の場面" }
                choose("キャンセル")
                choose("編集を続ける")
                waitUntil { nodes().none { it.text?.toString() == "変更を破棄しますか？" } }
                choose("保存")
                waitUntil { body(scenario) { it.markers.any { marker -> marker.hasNote } } }
                waitLayout(scenario)
                longPress(scenario, 10)
                choose("マーカー")
                waitUntil { body(scenario) { it.markers.size == 2 } }
                // 長押しした文字に付いている。
                assertEquals(2, body(scenario) { view ->
                    listOf(5, 10).mapNotNull { line -> spot(view, line).let { view.markerAt(it.x, it.y) } }
                }.toSet().size)
                body(scenario) { it.jump(3) }
                waitNode { it.contentDescription == "しおりを付ける" }
            }
            open(true) { scenario ->
                waitUntil { body(scenario) { it.markers.size == 2 } }
                body(scenario) { it.jump(4000); it.performClick() }
                tap("目次、しおり、メモ")
                choose("メモ")
                assertEquals(2, waitNodes("メモを編集", 2))
                tap("メモを編集")
                waitNode { it.className == "android.widget.EditText" }
                type("書き直した")
                choose("保存")
                waitNode { it.text?.toString() == "書き直した" }
                choose("しおり")
                val row = waitNode { it.className == "android.widget.LinearLayout" && it.isClickable && it.isVisibleToUser &&
                    (0 until it.childCount).any { i -> it.getChild(i)?.contentDescription == "しおりを削除" } }
                row.performAction(AccessibilityNodeInfo.ACTION_CLICK)
                // 行間の分だけ、読み始めからずれる。
                waitUntil { body(scenario) { it.currentStop < it.height / 20 } }
                body(scenario) { it.performClick() }
                tap("しおりを外す")
                waitNode { it.contentDescription == "しおりを付ける" }
            }
            assertEquals(listOf("書き直した", ""), AnnotationStore(saved, "127").items.map { it.note })
        } finally { prefs.edit().remove("continuous").remove(book.key).commit() }
    }

    private fun <T> body(scenario: ActivityScenario<ReaderActivity>, read: (BookViewport) -> T): T {
        var value: T? = null
        scenario.onActivity { value = read(viewport(it.root)) }
        @Suppress("UNCHECKED_CAST")
        return value as T
    }

    private fun waitNodes(name: String, count: Int): Int {
        waitUntil { nodes().count { it.contentDescription == name } == count }
        return count
    }

    private fun choose(title: String) {
        val node = waitNode { it.text?.toString() == title && it.isEnabled }
        val target = generateSequence(node) { it.parent }.first { it.isClickable }
        assertTrue(title, target.performAction(AccessibilityNodeInfo.ACTION_CLICK))
    }

    private fun type(value: String) {
        waitNode { it.className == "android.widget.EditText" }.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT,
            Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, value) })
    }

    // 画面の幅で行の位置が変わっても文字の上を押せるよう、組んだ行の始めの方を選ぶ。
    private fun spot(view: BookViewport, line: Int): PointF {
        val text = (0 until view.childCount).map(view::getChildAt).filterIsInstance<KumiTextView>()
            .first { it.visibility == View.VISIBLE && it.x < view.width && it.x + it.width > 0 }
        val rect = text.textRects(0, Int.MAX_VALUE)[line]
        return PointF(rect.centerX() - text.horizontalScrollView.scrollX + text.x,
            rect.top + rect.width() * 2.5f - text.scrollView.scrollY + text.y)
    }

    private fun longPress(scenario: ActivityScenario<ReaderActivity>, line: Int) {
        runner.waitForIdleSync()
        val point = body(scenario) { view ->
            val origin = IntArray(2)
            view.getLocationOnScreen(origin)
            spot(view, line).let { origin[0] + it.x to origin[1] + it.y }
        }
        val down = SystemClock.uptimeMillis()
        fun send(action: Int) {
            val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, point.first, point.second, 0)
            event.source = InputDevice.SOURCE_TOUCHSCREEN
            assertTrue(runner.uiAutomation.injectInputEvent(event, true))
            event.recycle()
        }
        send(MotionEvent.ACTION_DOWN)
        SystemClock.sleep(900)
        send(MotionEvent.ACTION_UP)
    }
}
