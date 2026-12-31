package dev.kumi.aozora

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup.LayoutParams
import androidx.test.platform.app.InstrumentationRegistry
import dev.kumi.KumiBook
import dev.kumi.KumiDocument
import dev.kumi.KumiSelectionView
import dev.kumi.KumiTextStyle
import dev.kumi.KumiTextView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SpreadTest {
    private val runner = InstrumentationRegistry.getInstrumentation()
    private val context: Context = runner.targetContext
    private val density = context.resources.displayMetrics.density
    // 端末の画面より広い見開きも、同じ dp の寸法で組む。
    private val width = (1180 * density).toInt()
    private val height = (700 * density).toInt()

    private fun format(vertical: Boolean, columns: Int = 2, width: Int = this.width, height: Int = this.height): BookViewport.Format {
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val values = catalog.presets.first().second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
        val frame = BookViewport.Format(width, height, density, vertical, true, KumiTextStyle(),
            (32 * density).toInt(), columns = columns, gutter = (64 * density).toInt())
        val extent = frame.extent / density
        return frame.copy(style = catalog.style(values, extent).copy(pageExtent = extent))
    }

    private fun document(text: String) = "<html><body><p>$text</p></body></html>"
    private fun viewport() = BookViewport(context).apply { layout(0, 0, this@SpreadTest.width, this@SpreadTest.height) }
    private fun BookViewport.pages() = (0 until childCount).mapNotNull { getChildAt(it) as? KumiTextView }.sortedBy { it.x }

    /** ページの左上を原点とする、原文の位置に対応する行の読み始め。ページの外なら null。 */
    private fun KumiTextView.lineStart(offset: Int, format: BookViewport.Format): Int? {
        val point = readingPoint(offset) ?: return null
        val local = if (format.vertical) horizontalScrollView.scrollX + format.textWidth - point.x
            else point.y - scrollView.scrollY
        return local.takeIf { it > -2 && it < format.extent - 2 }
    }

    @Test
    fun stopsHoldTwoPages() {
        val odd = BookLayout(listOf(900f, 600f), 300, true, columns = 2)
        assertEquals(5, odd.pageCount)
        assertEquals(2, odd.lastStop)
        assertEquals(0..1, odd.pagesIn(0))
        assertEquals(4..4, odd.pagesIn(2))
        assertEquals(1200, odd.end)
        assertEquals(600, odd.constrained(899))
        assertEquals(1200, odd.constrained(5000))
        assertEquals(1, odd.stopAt(900))
        val even = BookLayout(listOf(900.01f, 299.99f), 300, true, columns = 2)
        assertEquals(1, even.lastStop)
        assertEquals(2..3, even.pagesIn(1))
        assertEquals(0..0, BookLayout(listOf(30f), 300, true, columns = 2).pagesIn(0))
    }

    @Test
    fun onlyWideLargeScreensFitSpread() {
        val fits = BookViewport.Format.Companion::fitsSpread
        assertTrue(fits(1280f, 800f))
        assertTrue("折りたたみ端末を開いて横にしたとき", fits(841f, 701f))
        assertFalse("縦向き", fits(800f, 1280f))
        assertFalse("画面分割", fits(630f, 800f))
        assertFalse("横向きの電話", fits(915f, 412f))
    }

    @Test
    fun pagesFollowReadingDirectionAndEndOnOddPage() {
        for (vertical in listOf(true, false)) {
            val format = format(vertical)
            var sections = listOf("風", "海").map { document(it.repeat(2600)) }
            // 最後の見開きが一枚になる長さを、書式ごとの一ページの字数によらずに作る。
            if (format.measure(sections).pageCount % 2 == 0) sections = sections + document("終")
            val layout = format.measure(sections)
            assertEquals(1, layout.pageCount % 2)
            KumiBook(KumiDocument(sections.indices.map { it.toString() }, KumiDocument.Format.XHTML) { sections[it.toInt()] },
                format.style, format.textWidth, format.height, density).use { book ->
                assertEquals(book.pageCount, layout.pageCount)
                assertEquals(if (vertical) 1 else 0, book.spread(1)?.left)
            }
            runner.runOnMainSync {
                val view = viewport()
                view.effect = PageEffect.NONE
                view.install(sections, format, layout, null)
                val shown = view.pages()
                assertEquals(2, shown.size)
                assertEquals(format.sideInset.toFloat(), shown[0].x, 1f)
                assertEquals((width - format.sideInset).toFloat(), shown[1].x + shown[1].width, 1f)
                assertTrue(shown[1].x - shown[0].x - shown[0].width >= format.gutter)
                val first = requireNotNull(shown[if (vertical) 1 else 0].position)
                val second = requireNotNull(shown[if (vertical) 0 else 1].position)
                assertEquals("<html><body><p>".length, first.offset)
                assertTrue(second.offset > first.offset)
                view.turn(1)
                assertEquals(1, view.currentStop)
                assertEquals(2..3, view.pagesAt(1))
                view.jump(layout.lastStop)
                val last = view.pages().single()
                assertEquals("最後の一枚は先に読む側に置く", vertical, last.x > width / 2)
                view.turn(1)
                assertEquals(layout.lastStop, view.currentStop)
                view.turn(-1)
                assertEquals(2, view.pages().size)
                view.removeAllViews()
            }
        }
    }

    @Test
    fun repeatedRotationKeepsPositionOnSecondPage() {
        val parts = listOf(document("あいうえおかきくけこ".repeat(700)))
        for (vertical in listOf(true, false)) {
            val single = format(vertical, 1)
            val double = format(vertical)
            val one = single.measure(parts)
            val two = double.measure(parts)
            runner.runOnMainSync {
                val view = viewport()
                view.install(parts, single, one, null)
                view.jump(1)
                val start = requireNotNull(view.position)
                repeat(4) {
                    view.install(parts, double, two, view.position)
                    assertTrue(view.pages().any { it.lineStart(start.offset, double) != null })
                    view.install(parts, single, one, view.position)
                    assertEquals(1, view.currentStop)
                    assertEquals(start, view.position)
                }
                // 読み進めたら、画面の先頭を新しい読書位置にする。
                view.install(parts, double, two, start)
                view.jump(2)
                assertTrue(requireNotNull(view.position).offset > start.offset)
                view.removeAllViews()
            }
        }
    }

    @Test
    fun rotationKeepsPageStartingInsideRubyOrReferences() {
        // ページの境目が、長いルビの途中や、文字参照を含む段落の途中に来るようにする。
        val base = "春夏秋冬東西南北花鳥風月山川草木"
        val ruby = "<ruby>${base.repeat(3)}<rt>${"よみ".repeat(16)}</rt></ruby>".repeat(60)
        val references = "&amp;" + base.repeat(180)
        for ((name, text) in listOf("ルビ" to ruby, "文字参照" to references)) for (vertical in listOf(true, false)) {
            var inside = 0
            // 一ページの字数は画面の密度で変わる。境目が狙った場所に来るまで、段落の先頭に文字を足してずらす。
            for (shift in 0 until 48 step 7) {
                if (inside > 0) break
                val parts = listOf(document("序</p><p>" + "あ".repeat(shift) + text))
                val single = format(vertical, 1).let { it to it.measure(parts) }
                val double = format(vertical).let { it to it.measure(parts) }
                assertTrue(name, single.second.lastStop > 1)
                runner.runOnMainSync {
                    val view = viewport()
                    for ((first, second) in listOf(single to double, double to single)) for (stop in 1..first.second.lastStop) {
                        val note = "$name vertical=$vertical columns=${first.first.columns} shift=$shift stop=$stop"
                        view.install(parts, first.first, first.second, null)
                        view.jump(stop)
                        val start = requireNotNull(view.position)
                        if (parts[0][start.offset] != '<') inside++
                        repeat(3) {
                            view.install(parts, second.first, second.second, view.position)
                            // 位置がルビのタグを指すときは、その後の最初の文字を調べる。
                            view.found = (start.offset until start.offset + 16).map { BookRange(0, it, it + 1) }
                                .first { range -> view.pages().any { it.textRects(range.start, range.end).isNotEmpty() } }
                            assertTrue(note, view.showsFound)
                            view.found = null
                            view.install(parts, first.first, first.second, view.position)
                            assertEquals(note, stop, view.currentStop)
                            assertEquals(note, start, view.position)
                        }
                    }
                    view.removeAllViews()
                }
            }
            assertTrue("${name}の途中から始まるページがない", inside > 0)
        }
    }

    @Test
    fun headingAndMatchOnSecondPage() {
        val long = "本".repeat(600)
        for (vertical in listOf(true, false)) {
            val format = format(vertical)
            val sides = mutableSetOf<Boolean>()
            // 一ページの字数は画面の密度で変わる。章が左右両方のページから始まるまで、最初の章を長くする。
            for (extra in 0..1200 step 300) {
                if (sides.size == 2) break
                sides.clear()
                val book = parseBook("""
                    <body><div class="main_text"><h3>上</h3><p>$long${"本".repeat(extra)}</p><h3>中</h3><p>${long}針$long</p><h3>下</h3><p>$long</p></div></body>
                """)
                val layout = format.measure(book.sections)
                runner.runOnMainSync {
                    val view = viewport()
                    view.install(book.sections, format, layout, null, book.headings)
                    for (i in listOf(2, 0, 1)) {
                        view.jumpToHeading(i)
                        // 大見出しは新しいページから始まり、見開きのどちら側にもなり得る。
                        val page = view.pages().firstOrNull { it.lineStart(book.headings[i].offset, format) != null }
                        assertNotNull("vertical=$vertical extra=$extra heading=$i", page)
                        sides += requireNotNull(page).x > width / 2
                        assertTrue(requireNotNull(view.currentHeading) >= i)
                        if (i > 0) assertEquals(book.headings[i].position, view.position)
                    }
                    val section = book.sections.indexOfFirst { "針" in it }
                    val offset = book.sections[section].indexOf("針")
                    val range = BookRange(section, offset, offset + 1)
                    view.found = range
                    view.jump(range)
                    assertTrue(view.showsFound)
                    assertEquals(1, view.pages().count { it.lineStart(offset, format) != null })
                    view.removeAllViews()
                }
            }
            assertEquals("左右両方のページで始まる章を確かめる", 2, sides.size)
        }
    }

    @Test
    fun markersAndBookmarksOnBothPages() {
        val parts = listOf(document("あいうえおかきくけこ".repeat(700)))
        for (vertical in listOf(true, false)) {
            val format = format(vertical)
            val layout = format.measure(parts)
            runner.runOnMainSync {
                val view = viewport()
                view.effect = PageEffect.NONE
                view.install(parts, format, layout, null)
                view.jump(1)
                val starts = view.pages().map { requireNotNull(it.position).offset }
                assertEquals(2, starts.size)
                assertEquals("画面の先頭は先に読むページにある", starts.min(), requireNotNull(view.position).offset)
                for ((i, start) in starts.withIndex()) {
                    // 離れたページへ移ると表示を作り直すため、毎回取り直す。
                    val shown = view.pages()
                    assertEquals(2, shown.size)
                    val page = shown[i]
                    val note = "vertical=$vertical left=${i == 0}"
                    val range = BookRange(0, start + 40, start + 44)
                    view.markers = listOf(BookViewport.Marker("m", range, true))
                    assertTrue(note, view.showsStart(range))
                    val box = page.textRects(range.start, range.end).first()
                    val x = box.centerX() - page.horizontalScrollView.scrollX
                    val y = box.centerY() - page.scrollView.scrollY + page.y
                    assertEquals(note, "m", view.markerAt(page.x + x, y))
                    assertEquals(note, null, view.markerAt(shown[1 - i].x + x, y))
                    view.jump(0)
                    assertFalse(note, view.showsStart(range))
                    view.jump(range, context = false)
                    assertEquals(note, 1, view.currentStop)
                    assertEquals(note, range.start, view.position?.offset)
                }
                view.removeAllViews()
            }
        }
    }

    @Test
    fun curlTurnsAroundSpine() {
        runner.runOnMainSync {
            val layer = View(context).apply { layout(0, 0, 400, 200) }
            fun page(color: Int, left: Int) = View(context).apply { setBackgroundColor(color); layout(left, 0, left + 200, 200) }
            for (right in listOf(true, false)) {
                val paper = requireNotNull(PageCurl.capture(layer, layer, listOf(page(Color.RED, 0), page(Color.GREEN, 200)),
                    Color.WHITE, right, null, spread = true))
                paper.captureBack(layer, layer, listOf(page(Color.BLUE, 0), page(Color.YELLOW, 200)))
                fun pixels(progress: Float): Pair<Int, Int> {
                    val image = Bitmap.createBitmap(400, 200, Bitmap.Config.ARGB_8888)
                    paper.draw(Canvas(image), progress, 1)
                    return image.getPixel(20, 190) to image.getPixel(380, 190)
                }
                assertEquals(Color.RED to Color.GREEN, pixels(0f))
                // 開き終わる直前には、めくった側は次の画面が透けて見え、反対側は紙の裏が覆う。
                val (left, end) = pixels(0.98f)
                assertEquals(0, Color.alpha(if (right) left else end))
                val back = if (right) end else left
                assertTrue(if (right) Color.red(back) > 200 && Color.green(back) > 200 else Color.blue(back) > 200)
            }
        }
    }

    @Test
    fun continuousSelectionStartsInLaterSection() {
        val intent = Intent(context, LibraryActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val activity = runner.startActivitySync(intent)
        try {
            val width = (420 * density).toInt()
            val height = (360 * density).toInt()
            for (vertical in listOf(true, false)) {
                val base = format(vertical, 1, width = width, height = height)
                val format = base.copy(paged = false, sideInset = 0, gutter = 0, style = base.style.copy(pageExtent = null))
                // 選ばれた文字の位置を一つに決められるよう、同じ文字を二度使わない。
                val later = String(CharArray(900) { (0x4E00 + it).toChar() })
                val sections = listOf("あ".repeat(10), later).map(::document)
                val layout = format.measure(sections)
                lateinit var view: BookViewport
                lateinit var selection: KumiSelectionView
                runner.runOnMainSync {
                    view = BookViewport(activity)
                    activity.setContentView(view, LayoutParams(width, height))
                    view.install(sections, format, layout, null)
                    selection = view.getChildAt(view.childCount - 1) as KumiSelectionView
                }
                runner.waitForIdleSync()
                val down = SystemClock.uptimeMillis()
                val x = width * if (vertical) 0.4f else 0.3f
                val y = height * if (vertical) 0.3f else 0.6f
                fun touch(action: Int) = runner.runOnMainSync {
                    val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0)
                    view.dispatchTouchEvent(event)
                    event.recycle()
                }
                touch(MotionEvent.ACTION_DOWN)
                SystemClock.sleep(ViewConfiguration.getLongPressTimeout() + 260L)
                touch(MotionEvent.ACTION_UP)
                runner.runOnMainSync {
                    val selected = selection.selectedText.orEmpty()
                    val start = later.indexOf(selected)
                    assertTrue("vertical=$vertical $selected", selected.isNotEmpty() && start >= 0)
                    // 触れた場所の文字が選ばれている。
                    val page = view.pages().first { it.position?.chapter == "1" }
                    val head = "<html><body><p>".length + start
                    val slack = 24 * density
                    assertTrue("vertical=$vertical $start", page.textRects(head, head + selected.length).any {
                        it.offset(page.x - page.horizontalScrollView.scrollX, page.y - page.scrollView.scrollY)
                        it.inset(-slack, -slack)
                        it.contains(x, y)
                    })
                }
            }
        } finally {
            runner.runOnMainSync { activity.finish() }
        }
    }

    @Test
    fun selectionCrossesSpine() {
        val intent = Intent(context, LibraryActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val activity = runner.startActivitySync(intent)
        try {
            val text = "あいうえおかきくけこ".repeat(300)
            val width = (420 * density).toInt()
            val height = (360 * density).toInt()
            for (vertical in listOf(true, false)) for (parts in listOf(listOf(text), listOf(text.take(60), text))) {
                val note = "vertical=$vertical sections=${parts.size}"
                val format = format(vertical, width = width, height = height).copy(sideInset = 0, gutter = (20 * density).toInt())
                    .let { frame ->
                        val extent = frame.extent / density
                        frame.copy(style = format(vertical).style.copy(pageExtent = extent))
                    }
                val sections = parts.map(::document)
                val layout = format.measure(sections)
                lateinit var view: BookViewport
                lateinit var selection: KumiSelectionView
                runner.runOnMainSync {
                    view = BookViewport(activity)
                    activity.setContentView(view, LayoutParams(width, height))
                    view.install(sections, format, layout, null)
                    selection = view.getChildAt(view.childCount - 1) as KumiSelectionView
                }
                runner.waitForIdleSync()
                val down = SystemClock.uptimeMillis()
                fun touch(action: Int, x: Float, y: Float) = runner.runOnMainSync {
                    val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, width * x, height * y, 0)
                    view.dispatchTouchEvent(event)
                    event.recycle()
                }
                // 先のページの先頭から、綴じ目を越えて次のページまで選ぶ。
                touch(MotionEvent.ACTION_DOWN, if (vertical) 0.97f else 0.03f, 0.05f)
                SystemClock.sleep(ViewConfiguration.getLongPressTimeout() + 260L)
                for (step in 1..6) {
                    val x = 0.03f + 0.12f * step
                    touch(MotionEvent.ACTION_MOVE, if (vertical) 1 - x else x, 0.05f + 0.05f * step)
                }
                touch(MotionEvent.ACTION_UP, if (vertical) 0.25f else 0.75f, 0.35f)
                runner.runOnMainSync {
                    val selected = selection.selectedText.orEmpty()
                    assertTrue("$note ${selected.take(30)}", parts.joinToString("\n").startsWith(selected))
                    val second = view.pages()[if (vertical) 0 else 1]
                    val end = requireNotNull(second.position).offset - "<html><body><p>".length +
                        if (parts.size == 2) parts[0].length + 1 else 0
                    assertTrue("$note ${selected.length} > $end", selected.length > end)
                    assertEquals(0, view.currentStop)
                    view.jump(1)
                    assertEquals(null, selection.selectedText)
                }
            }
        } finally {
            runner.runOnMainSync { activity.finish() }
        }
    }
}
