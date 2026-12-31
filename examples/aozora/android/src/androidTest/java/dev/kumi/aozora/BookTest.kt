package dev.kumi.aozora

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import android.view.View
import android.view.MotionEvent
import androidx.test.platform.app.InstrumentationRegistry
import dev.kumi.reader.PageTaps
import dev.kumi.KumiTextView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BookTest {
    @Test
    fun tapSidesAreIndependentOfSwipeDirection() {
        val defaults = PageTaps()
        assertEquals(1, defaults.step(0.9f, true))
        assertEquals(1, defaults.step(0.1f, false))
        val left = defaults.copy(verticalRight = false)
        assertEquals(1, left.step(0.1f, true))
        assertEquals(1, left.step(0.1f, false))
        assertEquals(-1, left.step(0.9f, true))
        assertEquals(null, left.step(0.5f, true))
        assertEquals(null, left.step(0.5f, false))
    }

    @Test
    fun searchAndOfflineBooks() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val catalog = Book.catalog(context)
        assertEquals(catalog.size, catalog.distinctBy { it.id }.size)
        val query = Book.query("ﾅﾂﾒ　こころ")
        assertTrue(catalog.any { book -> book.id == "773" && query.all { it in book.terms } })
        val bundled = catalog.filter { it.rank in 0..4 }
        assertEquals(5, bundled.size)
        for (book in bundled) {
            val parts = book.load(context).sections
            assertTrue(book.title, "<ruby>" in parts.first())
            assertTrue(book.title, "底本" in parts.last())
            if (book.id == "773") {
                assertTrue(parts.size > 10)
                assertTrue(parts.any { "挘" in it })
            }
        }
    }

    @Test
    fun presetsRestoreCustomLayoutAndRespectRubyHeight() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val prefs = context.getSharedPreferences("test-style", 0)
        prefs.edit().clear().apply()
        val catalog = ReadingStyle(context, prefs)
        val first = catalog.restore()
        val draft = first + mapOf("font-size" to "24", "paragraphRows" to "2", "line-height" to "1.5",
            "--kumi-ruby-scale" to "0.625", "--kumi-ruby-gap" to "0.125")
        assertEquals(0, catalog.presets.indexOfFirst { it.second == first })
        assertEquals("18", catalog.restore()["font-size"])
        catalog.save(draft)
        val style = catalog.style(draft, 410f)
        val pitch = requireNotNull(style.lineHeight)
        assertTrue(pitch >= 1.8125f)
        assertEquals(2 * pitch, style.paragraphSpacing)
        assertTrue("font-size:24" in style.styleSheet.orEmpty())
        catalog.save(catalog.presets[2].second)
        assertEquals("horizontal-tb", catalog.restore()["writing-mode"])
        assertEquals(draft, catalog.restore(custom = true))
        prefs.edit().putString("style.current", """{"line-break":"other"}""").apply()
        assertEquals("normal", catalog.restore()["line-break"])
    }

    /** 指定できる最大の文字と端末の最大の倍率を重ねても、ページを組めて同じ箇所に戻れる。 */
    @Test
    fun systemTextSizeIsIndependentOfPresetsAndKeepsPosition() {
        val runner = InstrumentationRegistry.getInstrumentation()
        val normal = runner.targetContext
        val config = android.content.res.Configuration(normal.resources.configuration)
        fun catalog(scale: Float): ReadingStyle {
            config.fontScale = scale
            val context = normal.createConfigurationContext(config)
            return ReadingStyle(context, context.getSharedPreferences("test-text-size", 0))
        }
        val plain = catalog(1f)
        val large = catalog(2f)
        val first = plain.presets.first().second
        assertEquals("off", first["system-text-size"])
        assertEquals(plain.style(first, 410f), large.style(first, 410f))
        val follows = first + ("system-text-size" to "on")
        assertEquals(0, plain.presetIndex(follows))
        val next = plain.applying(plain.presets[2].second, follows)
        assertEquals(2, plain.presetIndex(next))
        assertEquals("on", next["system-text-size"])
        assertTrue(plain.style(next, 410f) != large.style(next, 410f))

        val density = normal.resources.displayMetrics.density
        val paragraph = "<p>" + "<ruby>承<rt>うけたまわ</rt></ruby>る雨の夜、".repeat(60) + "</p>"
        val source = "<html><body><h3>第一章</h3>$paragraph$paragraph</body></html>"
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) runner.runOnMainSync {
            val values = follows + mapOf("font-size" to "32",
                "writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 850 else 1500) / density
            val body = BookViewport(normal)
            val stops = listOf(plain, large).map { catalog ->
                val style = catalog.style(values, extent).copy(pageExtent = if (paged) extent else null)
                val format = BookViewport.Format(930, 1500, density, vertical, paged, style, sideInset = 40)
                val layout = format.measure(listOf(source))
                body.install(listOf(source), format, layout, dev.kumi.KumiPosition("0", 1200))
                val shown = requireNotNull(body.position).offset
                assertTrue("$vertical $paged $shown", shown in (if (paged) 1 else 1100)..1200)
                layout.lastStop
            }
            assertTrue(stops[1] > stops[0])
        }
    }

    @Test
    fun markupAndSplitting() {
        val long = "本".repeat(4000)
        val source = """
            <body><div class="metadata">表題</div><div class="main_text">
            <div><ruby><rb>空</rb><rp>（</rp><rt>そら</rt><rp>）</rp></ruby>&amp;<img alt="星"/></div>
            $long<br/>終</div><div class="bibliographical_information">底本</div></body>
        """
        val parts = listOf("<ruby>空<rt>そら</rt></ruby>&amp;星", long, "終", "底本")
        assertEquals(parts.map { "<html><body><p>$it</p></body></html>" }, parseBook(source).sections)
    }

    @Test(expected = UnsupportedBook::class)
    fun rejectsMissingText() {
        parseBook("<body><div class='bibliographical_information'>底本</div></body>")
    }
}

class BookViewportTest {
    @Test
    fun foldReachesBothScreenEdges() {
        val runner = InstrumentationRegistry.getInstrumentation()
        runner.runOnMainSync {
            val layer = View(runner.targetContext).apply { layout(0, 0, 200, 400) }
            val body = View(runner.targetContext).apply { layout(0, 50, 200, 350) }
            val page = View(runner.targetContext).apply { layout(0, 0, 200, 300) }
            for (right in listOf(true, false)) {
                val paper = requireNotNull(PageCurl.capture(layer, body, listOf(page), Color.WHITE, right, null))
                val image = Bitmap.createBitmap(200, 400, Bitmap.Config.ARGB_8888)
                image.eraseColor(Color.WHITE)
                paper.draw(Canvas(image), .5f, 1)
                for (y in listOf(0, image.height - 1)) {
                    assertTrue((0 until image.width).any { Color.red(image.getPixel(it, y)) < 220 })
                }
            }
        }
    }

    @Test
    fun stopsAndSectionBoundaries() {
        val pages = BookLayout(listOf(900.01f, 299.99f), 300, true)
        assertEquals(3, pages.lastStop)
        assertEquals(600, pages.constrained(895))
        assertEquals(900, pages.constrained(1200))
        assertEquals(0, pages.section(899))
        assertEquals(1, pages.section(900))
        val continuous = BookLayout(listOf(734f, 183f), 300, false)
        assertEquals(617, continuous.lastStop)
        assertEquals(513, continuous.constrained(513))
        assertEquals(617, continuous.constrained(2000))
        assertEquals(0, BookLayout(listOf(30f), 300, false).lastStop)
    }

    @Test
    fun marginsScrollWithVerticalText() {
        val runner = InstrumentationRegistry.getInstrumentation()
        val context = runner.targetContext
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        val style = catalog.style(catalog.presets.first().second, 850 / density)
        val format = BookViewport.Format(930, 1500, density, true, false, style, sideInset = 40)
        val parts = listOf("<html><body><p>${"風".repeat(1800)}</p></body></html>")
        val layout = format.measure(parts)
        runner.runOnMainSync {
            val view = BookViewport(context)
            view.layout(0, 0, 930, 1500)
            view.install(parts, format, layout, null)
            val surface = view.getChildAt(0)
            assertEquals(-40f, surface.x, 1f)
            view.jump(180)
            assertEquals(0f, surface.x, 1f)
            assertEquals(view.width, surface.width)
            view.jump(layout.lastStop)
            assertEquals(40f, surface.x, 1f)
            view.removeAllViews()
        }
    }

    /** 文字参照を含む段落では全文字が同じ原文範囲を持ち、ルビはページをまたぐ。それでも組み直しで前のページへ戻らない。 */
    @Test
    fun positionKeepsPageInSharedRangesAndRuby() {
        val runner = InstrumentationRegistry.getInstrumentation()
        val context = runner.targetContext
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        val text = "静かな海辺を<ruby>長々逍遥散策<rt>ながながしょうようさんさく</rt></ruby>した。".repeat(160)
        val parts = listOf("A&amp;B$text", text).map { "<html><body><p>$it</p></body></html>" }
        for (vertical in listOf(true, false)) {
            val values = catalog.presets.first().second +
                ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 930 else 1500) / density
            val style = catalog.style(values, extent).copy(pageExtent = extent)
            val format = BookViewport.Format(930, 1500, density, vertical, true, style)
            val layout = format.measure(parts)
            assertTrue(layout.lastStop > 6)
            runner.runOnMainSync {
                val view = BookViewport(context)
                view.layout(0, 0, 930, 1500)
                view.install(parts, format, layout, null)
                for (stop in 0..layout.lastStop) {
                    view.jump(stop)
                    val position = view.position
                    view.install(parts, format, layout, position)
                    assertEquals("vertical=$vertical", stop, view.currentStop)
                    assertEquals("vertical=$vertical $stop", position, view.position)
                }
                view.removeAllViews()
            }
        }
    }

    @Test
    fun pagesReachBothSectionsAndRestoreAcrossModes() {
        val runner = InstrumentationRegistry.getInstrumentation()
        val context = runner.targetContext
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        val parts = listOf("風", "海").map { "<html><body><p>${it.repeat(1300)}</p></body></html>" }
        for (vertical in listOf(true, false)) {
            val values = catalog.presets.first().second +
                ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 930 else 1500) / density
            val style = catalog.style(values, extent)
            val format = BookViewport.Format(930, 1500, density, vertical, true, style.copy(pageExtent = extent))
            val pages = format.measure(parts)
            val continuous = format.copy(paged = false, style = style)
            val scroll = continuous.measure(parts)
            runner.runOnMainSync {
                val view = BookViewport(context)
                view.layout(0, 0, 930, 1500)
                view.install(parts, format, pages, null)
                assertEquals("0", view.position?.chapter)
                fun pageCount() = (0 until view.childCount).count { view.getChildAt(it) is KumiTextView }
                val time = SystemClock.uptimeMillis()
                fun touch(action: Int, dx: Float, elapsed: Long) {
                    val x = 465f + if (vertical) dx else -dx
                    val event = MotionEvent.obtain(time, time + elapsed, action, x, 700f, 0)
                    view.onTouchEvent(event)
                    event.recycle()
                }
                touch(MotionEvent.ACTION_DOWN, 0f, 0)
                touch(MotionEvent.ACTION_MOVE, 290f, 150)
                assertEquals(2, pageCount())
                assertEquals(0, view.currentStop)
                touch(MotionEvent.ACTION_CANCEL, 290f, 200)
                // 移動中にスライダーから別の区間へ移動しても、元のアニメーションに戻らない。
                view.effect = PageEffect.NONE
                view.jump(0)
                view.turn(1)
                assertEquals(1, view.currentStop)
                view.scrub(pages.lastStop, false)
                assertEquals(1, view.currentStop)
                view.effect = PageEffect.CURL
                view.scrub(pages.lastStop, false)
                if (animationsEnabled(context)) assertEquals(pages.lastStop, view.currentStop)
                view.cancelScrub()
                assertEquals(1, view.currentStop)
                view.scrub(pages.lastStop, true)
                assertEquals(pages.lastStop, view.currentStop)
                assertEquals(1, pageCount())
                assertEquals("1", view.position?.chapter)
                val saved = requireNotNull(view.position)
                assertTrue(saved.offset > 0)
                view.install(parts, format, pages, saved)
                assertEquals(pages.lastStop, view.currentStop)
                view.install(parts, continuous, scroll, saved)
                assertEquals("1", view.position?.chapter)
                val target = scroll.starts[1] - (100 * density).toInt()
                view.jump(target)
                assertEquals(2, pageCount())
                val boundary = requireNotNull(view.position)
                assertEquals("0", boundary.chapter)
                view.install(parts, continuous, scroll, boundary)
                assertTrue(kotlin.math.abs(view.currentStop - target) < 50 * density)
                view.jump(scroll.starts[1])
                assertEquals(1, pageCount())
                assertEquals("1", view.position?.chapter)
                view.jump(0)
                assertEquals("0", view.position?.chapter)
                view.removeAllViews()
            }
        }
    }
}

class HeadingTest {
    @Test
    fun bundledOutline() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val books = Book.catalog(context)
        for ((id, count) in listOf("773" to 113, "456" to 9, "127" to 0)) {
            val content = books.first { it.id == id }.load(context)
            assertEquals(count, content.headings.size)
            if (id == "773") {
                assertEquals(3, content.headings.count { it.level == 3 })
                assertEquals("上　先生と私  /  一", content.headings.caption(1))
            }
            if (id == "456") assertEquals("一、午后の授業", content.headings.first().title)
        }
    }

    @Test
    fun navigateAndRestore() {
        val long = "本".repeat(1700)
        val book = parseBook("""
            <body><div class="main_text"><h3>上</h3><p>𠮷$long</p>
            <h4><a>月&amp;<ruby>星<rt>ほし</rt></ruby></a></h4><p>$long</p>
            <h5>小節</h5><p>$long</p><h3>下</h3><p>$long</p></div></body>
        """)
        assertEquals(listOf(3, 4, 5, 3), book.headings.map { it.level })
        assertEquals("月&星", book.headings[1].title)
        assertEquals("上  /  月&星  /  小節", book.headings.caption(2))
        for (item in book.headings) {
            val text = book.sections[item.section]
            assertEquals(item.title.first(), text[text.offsetByCodePoints(0, item.offset)])
            assertEquals(item.position, book.restore(book.bookmark(item.position)))
        }
        val runner = InstrumentationRegistry.getInstrumentation()
        val context = runner.targetContext
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-viewport", 0))
        val density = context.resources.displayMetrics.density
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val values = catalog.presets.first().second +
                ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
            val extent = (if (vertical) 850 else 1500) / density
            val style = catalog.style(values, extent).copy(pageExtent = if (paged) extent else null)
            val format = BookViewport.Format(930, 1500, density, vertical, paged, style, sideInset = 40)
            val layout = format.measure(book.sections)
            runner.runOnMainSync {
                val view = BookViewport(context)
                view.layout(0, 0, 930, 1500)
                view.install(book.sections, format, layout, null, book.headings)
                for (i in listOf(3, 1, 2, 0)) {
                    view.jumpToHeading(i)
                    val note = "vertical=$vertical paged=$paged heading=$i"
                    assertEquals(note, i, view.currentHeading)
                    val position = requireNotNull(view.position)
                    assertEquals(position, book.restore(book.bookmark(position)))
                    assertEquals(note, book.headings[i].section.toString(), position.chapter)
                    if (paged && i == 3) assertEquals(note, book.headings[i].offset, position.offset)
                    val stop = view.currentStop
                    view.install(book.sections, format, layout, position, book.headings)
                    assertEquals(note, i, view.currentHeading)
                    if (paged) assertEquals(note, stop, view.currentStop)
                }
            }
        }
    }
}
