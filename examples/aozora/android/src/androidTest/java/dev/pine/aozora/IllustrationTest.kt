package dev.pine.aozora

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.test.platform.app.InstrumentationRegistry
import dev.pine.PinePosition
import dev.pine.PineTextView
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs

private const val BASE = "https://www.aozora.gr.jp/cards/000001/files/1_2.html"
private fun url(name: String) = "https://www.aozora.gr.jp/cards/000001/files/$name"

private fun png(width: Int, height: Int, color: Int = Color.RED): ByteArray {
    val image = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    image.eraseColor(color)
    return ByteArrayOutputStream().also { image.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
}

private class Reply(val code: Int, val data: ByteArray = ByteArray(0), val length: Int = -1, val location: String? = null)

class IllustrationTest {
    private val runner = InstrumentationRegistry.getInstrumentation()
    private val directory = File(runner.targetContext.cacheDir, "test-${System.nanoTime()}")
    private val replies = Collections.synchronizedMap(mutableMapOf<String, Reply>())
    private val requested = Collections.synchronizedList(mutableListOf<String>())
    private val files = IllustrationFiles(directory, "test") { address ->
        requested.add(address)
        object : HttpURLConnection(URL(address)) {
            val reply = replies[address] ?: Reply(404)
            override fun connect() = Unit
            override fun disconnect() = Unit
            override fun usingProxy() = false
            override fun getResponseCode() = if (reply.code < 0) throw IOException("offline") else reply.code
            override fun getContentLength() = reply.length
            override fun getHeaderField(name: String?) = if (name == "Location") reply.location else null
            override fun getInputStream(): InputStream = ByteArrayInputStream(reply.data)
        }
    }

    @After fun clean() { directory.deleteRecursively() }

    private val source = """
        <body><div class="main_text"><h4>𠮷見出し</h4>前の段落。<br/>
        <img class="illustration" width="300" height="400" src="fig1.png" alt="「図」&lt;一&gt; &amp; 二"/><br/>
        <span class="caption">説明</span><br/>
        値は<img class="illustration" width="19" height="18" src="fig2.png" alt="ｓの数式"/>と<img src="../../../gaiji/1-84/1-84-77.png" alt="外字" class="gaiji"/>です。<br/>
        　上の<img width="400" height="90" src="fig3.png" alt="長い式"/>下の文。<br/>
        　<img src="fig4.gif" alt=""/><br/>
        <ruby><rb><img width="20" height="20" src="fig5.png" alt="梵"/></rb><rt>おん</rt></ruby>。<br/>
        <img width="30" height="30" src="https://example.com/a.png" alt="外部"/>終わり。<br/>
        <h3>章<img width="300" height="300" src="fig6.png" alt="飾り"/></h3>末尾。</div></body>
    """
    private fun parse(text: String, base: String? = BASE) =
        parseBook(text, base) { if (it == "1-84-77.png") "挘" else null }

    @Test
    fun addressIsLimitedToWorkFiles() {
        for (name in listOf("fig1.png", "fig42366_01.PNG", "../../000123/files/a-b.jpg", url("x.gif")))
            assertNotNull(name, Illustration.resolve(name, BASE))
        for (name in listOf("http://www.aozora.gr.jp/cards/000001/files/x.png", "//example.com/cards/000001/files/x.png",
            "https://www.aozora.gr.jp.example.com/cards/000001/files/x.png",
            "https://user@www.aozora.gr.jp/cards/000001/files/x.png",
            "https://www.aozora.gr.jp:8443/cards/000001/files/x.png", "fig.png?x=1", "fig.png#x", "fig.svg",
            "../../../images/x.png", "../files.png", "data:image/png;base64,AAAA", "%2e%2e/x.png", ""))
            assertNull(name, Illustration.resolve(name, BASE))
        assertNull(Illustration.resolve("fig1.png", null))
    }

    @Test
    fun markupKeepsGaijiAndSavedPositions() {
        // 取得元を渡さない場合の結果は、挿絵を代替テキストにしていた版と同じ。
        val old = parse(source, null)
        val new = parse(source)
        assertTrue(old.illustrations.isEmpty())
        val items = new.illustrations.getValue(0)
        assertEquals(listOf("fig1.png", "fig2.png", "fig3.png", "fig4.gif"), items.map { it.url.substringAfterLast('/') })
        assertEquals(listOf(false, true, false, false), items.map { it.inline })
        assertNull(items[3].size)
        val body = new.sections[0]
        for (part in listOf("<p>前の段落。</p><img alt=\"「図」&lt;一&gt; &amp; 二\" ", "/><p>説明</p><p>値は<img ", "/>と挘です。</p>",
            "<p>　上の</p><img ", "/><p>下の文。</p><img alt=\"\" ", "/><p><ruby>梵<rt>おん</rt></ruby>。</p>",
            "<p>外部終わり。</p>", "<h3>章飾り</h3>")) assertTrue(part, part in body)
        for (item in items) {
            val start = body.offsetByCodePoints(0, item.start)
            val text = body.substring(start, body.offsetByCodePoints(start, item.length))
            assertTrue(text, text.startsWith("<img ") && text.endsWith("/>"))
        }
        fun position(word: String, content: BookContent): PinePosition {
            val index = content.sections[0].indexOf(word)
            assertTrue(word, index >= 0)
            return PinePosition("0", content.sections[0].codePointCount(0, index))
        }
        for (word in listOf("𠮷見出し", "前の段落", "説明", "値は", "と挘", "です。", "上の", "下の文", "梵", "外部終わり", "章飾り", "末尾")) {
            val saved = old.bookmark(position(word, old))
            assertEquals(word, saved, new.bookmark(position(word, new)))
            assertEquals(word, position(word, new), new.restore(saved))
        }
        for ((item, alt) in items.zip(listOf("「図」&lt;一", "ｓの数式", "長い式"))) {
            val current = PinePosition("0", item.start)
            assertEquals(current, new.restore(old.bookmark(position(alt, old))))
            assertEquals(current, new.restore(new.bookmark(current)))
        }
        assertEquals(old.headings.map { it.title }, new.headings.map { it.title })
        for (item in new.headings) assertEquals(item.position, new.restore(new.bookmark(item.position)))
    }

    @Test
    fun sectionsSplitAtTheSamePlaces() {
        val image = "<img width=\"300\" height=\"300\" src=\"a.png\" alt=\"${"説".repeat(500)}\"/>"
        val lines = (0 until 30).joinToString("") { "$image<br/>第${it}段落${"本".repeat(300)}。<br/>" }
        val text = "<body><div class=\"main_text\">$lines</div></body>"
        val old = parse(text, null)
        val new = parse(text)
        assertTrue(old.sections.size > 3)
        assertEquals(old.sections.size, new.sections.size)
        for (index in 0 until 30) assertEquals(old.sections.indexOfFirst { "第${index}段落" in it },
            new.sections.indexOfFirst { "第${index}段落" in it })
    }

    /** textScale を渡すと、端末の文字サイズに合わせる設定で組む。 */
    private fun format(vertical: Boolean, paged: Boolean, textScale: Float? = null): BookViewport.Format {
        val context = runner.targetContext.let { base ->
            val config = android.content.res.Configuration(base.resources.configuration)
            config.fontScale = textScale ?: 1f
            base.createConfigurationContext(config)
        }
        val catalog = ReadingStyle(context, context.getSharedPreferences("test-style", 0))
        val values = catalog.presets[0].second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb") +
            ("system-text-size" to if (textScale == null) "off" else "on")
        // 表示側は端末の密度で組むので、測る側も同じ密度に揃える。
        val density = context.resources.displayMetrics.density
        val width = (360 * density).toInt()
        val height = (640 * density).toInt()
        val inset = (18 * density).toInt()
        val extent = (if (vertical) width - 2 * inset else height) / density
        val style = catalog.style(values, extent).copy(pageExtent = if (paged) extent else null)
        return BookViewport.Format(width, height, density, vertical, paged, style, inset, catalog.fontSize(values))
    }

    private fun codePoints(text: String) = text.codePointCount(0, text.length)

    @Test
    fun boxesKeepAspectAndOffsets() {
        val content = parse(source)
        val last = content.illustrations.getValue(0)[3]
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val format = format(vertical, paged)
            val first = IllustratedText(content, format, IllustrationShapes())
            assertEquals(4, first.items[0].size)
            for ((item, box) in first.items[0]) {
                val natural = item.size ?: IllustrationBox.unknown
                assertEquals(natural.width / natural.height, box.image.width() / box.image.height(), .001f)
                assertTrue(box.image.left > -.01f && box.image.right < box.size.width + .01f)
                assertTrue(box.image.top > -.01f && box.image.bottom < box.size.height + .01f)
                if (!item.inline) assertTrue(box.image.width() <= natural.width + .01f)
            }
            val second = IllustratedText(content, format, IllustrationShapes(
                mapOf(url("fig4.gif") to ImageSize(4000f, 50f)), setOf(url("fig2.png"))))
            assertEquals(3, second.items[0].size)
            assertFalse(first.sections == second.sections)
            assertEquals(codePoints(first.sections[0]), codePoints(second.sections[0]))
            assertTrue(Regex("値は<span +>ｓの数式</span>と").containsMatchIn(second.sections[0]))
            fun tail(text: String) = text.substring(text.offsetByCodePoints(0, last.start + last.length))
            assertEquals(tail(first.sections[0]), tail(second.sections[0]))
        }
    }

    @Test
    fun fetchChecksRedirectSizeAndFormat() {
        replies[url("ok.png")] = Reply(200, png(30, 20))
        replies[url("moved.png")] = Reply(302, location = "ok.png")
        replies[url("outside.png")] = Reply(302, location = "https://example.com/cards/000001/files/ok.png")
        replies["https://example.com/cards/000001/files/ok.png"] = Reply(200, png(30, 20))
        replies[url("loop.png")] = Reply(301, location = url("loop.png"))
        replies[url("large.png")] = Reply(200, png(3, 2), IllustrationFiles.MAX_BYTES + 1)
        replies[url("silent.png")] = Reply(200, ByteArray(IllustrationFiles.MAX_BYTES + 1))
        replies[url("text.png")] = Reply(200, "<html></html>".toByteArray())
        val size = ImageSize(30f, 20f)
        assertEquals(size, files.fetch(url("ok.png")))
        assertEquals(size, files.cachedSize(url("ok.png")))
        assertEquals(size, files.fetch(url("moved.png")))
        for (address in listOf("outside.png", "loop.png", "large.png", "silent.png", "text.png", "none.png").map(::url) +
            "https://example.com/a.png") {
            try {
                files.fetch(address)
                fail(address)
            } catch (_: IOException) {}
            assertNull(files.cachedSize(address))
        }
        assertFalse(requested.any { "example.com" in it })
        files.file(url("ok.png")).writeText("broken")
        assertNull(files.cachedSize(url("ok.png")))
        assertFalse(files.file(url("ok.png")).exists())
    }

    @Test
    fun pixelLimitAndDownsampling() {
        files.directory.mkdirs()
        files.file(url("big.png")).writeBytes(png(1200, 600))
        assertEquals(300, files.bitmap(url("big.png"), 300f, 150f)?.width)
        assertEquals(600, files.bitmap(url("big.png"), 400f, 200f)?.width)
        assertEquals(1200, files.bitmap(url("big.png"), 5000f, 2500f)?.width)
        // PNG の先頭に書かれた寸法を巨大な値に変え、展開する前に断ることを確かめる。
        val huge = png(8, 8)
        java.nio.ByteBuffer.wrap(huge).putInt(16, 8000).putInt(20, 4001)
        val crc = java.util.zip.CRC32().apply { update(huge, 12, 17) }.value.toInt()
        java.nio.ByteBuffer.wrap(huge).putInt(29, crc)
        files.file(url("big.png")).writeBytes(huge)
        assertNull(files.cachedSize(url("big.png")))
    }

    private fun load(store: IllustrationStore) {
        val done = CountDownLatch(1)
        runner.runOnMainSync {
            store.onSettled = { done.countDown() }
            store.load(0)
        }
        assertTrue(done.await(10, TimeUnit.SECONDS))
    }

    @Test
    fun storeReportsFailuresAndRecovers() {
        val content = parse(source)
        replies[url("fig1.png")] = Reply(200, png(300, 400))
        replies[url("fig2.png")] = Reply(500)
        replies[url("fig3.png")] = Reply(200, png(400, 300))
        val store = IllustrationStore(content, files)
        store.restore()
        load(store)
        assertEquals(2, store.failures)
        assertEquals(setOf(url("fig2.png")), store.shapes.missing)
        assertEquals(mapOf(url("fig3.png") to ImageSize(400f, 300f)), store.shapes.sizes)
        replies[url("fig2.png")] = Reply(200, png(19, 18))
        replies[url("fig4.gif")] = Reply(200, png(50, 40))
        requested.clear()
        load(store)
        assertEquals(2, requested.size)
        assertEquals(0, store.failures)
        assertTrue(store.shapes.missing.isEmpty())
        // 開き直したときは通信せずに同じ大きさが分かる。
        requested.clear()
        val reopened = IllustrationStore(content, files)
        reopened.restore()
        assertEquals(store.shapes, reopened.shapes)
        runner.runOnMainSync { reopened.load(0) }
        assertTrue(requested.isEmpty())
        store.close()
        reopened.close()
    }

    @Test
    fun viewportDrawsImagesAndKeepsPosition() {
        val filler = (0 until 12).joinToString("") { "第${it}段落。" + "風が吹いた。".repeat(15) + "<br/>" }
        val content = parse("""
            <body><div class="main_text">$filler<img width="300" height="2" src="fig1.png" alt="図"/><br/>目印の段落。<img width="20" height="20" src="fig2.png" alt="式"/>が続く。<br/>$filler
            <img width="200" height="200" src="fig3.png" alt="終わりの図"/><br/>$filler</div></body>
        """)
        assertEquals(1, content.sections.size)
        replies[url("fig1.png")] = Reply(200, png(300, 300))
        replies[url("fig2.png")] = Reply(200, png(20, 20))
        val store = IllustrationStore(content, files)
        load(store)
        val mark = content.sections[0].let { it.codePointCount(0, it.indexOf("目印")) }
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val name = "$vertical $paged"
            val format = format(vertical, paged)
            val before = IllustratedText(content, format, IllustrationShapes())
            val old = format.measure(before.sections, before.widths)
            val after = IllustratedText(content, format, store.shapes)
            val layout = format.measure(after.sections, after.widths, before.sections to old)
            if (!vertical && !paged) assertTrue(layout.lengths[0] > old.lengths[0] + 200 * format.density)
            lateinit var view: BookViewport
            lateinit var plates: IllustrationPlates
            fun checkMark() {
                val first = requireNotNull(view.position).offset
                if (!paged) return assertEquals(name, mark, first)
                val stop = view.currentStop
                view.jump(stop + 1)
                val next = requireNotNull(view.position).offset
                view.jump(stop)
                assertTrue("$name $first $mark $next", first <= mark && mark < next)
            }
            runner.runOnMainSync {
                view = BookViewport(runner.targetContext)
                view.layout(0, 0, format.width, format.height)
                view.install(before.sections, format, old, PinePosition("0", mark))
                checkMark()
                plates = IllustrationPlates(runner.targetContext, after.items, store, Color.BLACK, format.density)
                view.install(after.sections, format, layout, PinePosition("0", mark), plates = plates)
                checkMark()
                // 測った長さと表示の長さが違うと、続く区間の位置がずれる。
                val text = (0 until view.childCount).map(view::getChildAt).filterIsInstance<PineTextView>().first()
                val shown = if (vertical) text.scrollView.width else text.renderer.height
                assertTrue("$name $shown ${layout.starts}", abs(shown - (layout.starts[1] - layout.starts[0])) <= 2)
                view.install(after.sections, format, layout,
                    PinePosition("0", after.items[0][0].illustration.start), plates = plates)
            }
            var area = IntArray(4)
            val deadline = System.nanoTime() + 5_000_000_000
            do {
                runner.runOnMainSync { area = redArea(view) }
                if (area[2] == 0) Thread.sleep(50)
            } while (area[2] == 0 && System.nanoTime() < deadline)
            val width = area[2] - area[0]
            assertTrue("$name $width", width > 200 * format.density)
            assertTrue("$name $width ${area[3] - area[1]}", abs(width - (area[3] - area[1])) <= 3 * format.density)
            runner.runOnMainSync {
                // 取得できない図の枠だけが再試行の対象になる。
                val failed = after.items[0][2]
                view.install(after.sections, format, layout, PinePosition("0", failed.illustration.start), plates = plates)
                var hits = 0
                for (x in 10 until format.width step 40) for (y in 10 until format.height step 40)
                    if (view.canRetryIllustration(x.toFloat(), y.toFloat())) hits++
                val cell = (40 / format.density) * (40 / format.density)
                val expected = failed.box.size.width * failed.box.size.height
                assertTrue("$name $hits $expected", hits * cell in expected * .6f..expected * 1.4f)
            }
        }
        store.close()
    }

    /** 端末の設定で本文を拡大しても、文中の数式の画像は本文の文字と同じ比率で大きくなる。 */
    @Test
    fun inlineImagesFollowSystemTextSize() {
        val content = parse("""
            <body><div class="main_text">式の<img width="12" height="12" src="fig1.png" alt="式"/>が続く。</div></body>
        """)
        replies[url("fig1.png")] = Reply(200, png(48, 48, Color.BLACK))
        val store = IllustrationStore(content, files)
        load(store)
        val next = SearchIndex(content.sections).find("が").first().range
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val letters = listOf(1f, 2f).map { scale ->
                val name = "$vertical $paged $scale"
                val format = format(vertical, paged, scale)
                val text = IllustratedText(content, format, store.shapes)
                val layout = format.measure(text.sections, text.widths)
                lateinit var view: BookViewport
                var letter = 0f
                runner.runOnMainSync {
                    view = BookViewport(runner.targetContext)
                    view.layout(0, 0, format.width, format.height)
                    // 文中の画像は本文の文字の色で塗られる。
                    val plates = IllustrationPlates(runner.targetContext, text.items, store, Color.RED, format.density)
                    view.install(text.sections, format, layout, null, plates = plates)
                    val surface = (0 until view.childCount).map(view::getChildAt).filterIsInstance<PineTextView>().first()
                    val rect = surface.textRects(next.start, next.end).first()
                    letter = if (vertical) rect.height() else rect.width()
                }
                assertEquals(name, format.fontSize * format.density, letter, format.density)
                var area = IntArray(4)
                val deadline = System.nanoTime() + 5_000_000_000
                do {
                    runner.runOnMainSync { area = redArea(view) }
                    if (area[2] == 0) Thread.sleep(50)
                } while (area[2] == 0 && System.nanoTime() < deadline)
                // 底本の画像は、16 ピクセルの本文に合わせた大きさで書かれている。
                assertEquals(name, letter * 12 / 16, (area[2] - area[0]).toFloat(), 2 * format.density)
                assertEquals(name, letter * 12 / 16, (area[3] - area[1]).toFloat(), 2 * format.density)
                letter
            }
            assertTrue(letters[1] > letters[0] * 1.4f)
        }
        store.close()
    }

    @Test
    fun spreadKeepsImagesOnBothPages() {
        val density = runner.targetContext.resources.displayMetrics.density
        for (vertical in listOf(true, false)) {
            val shown = mutableSetOf<Boolean>()
            val retried = mutableSetOf<Boolean>()
            // 前の段落の数を変えて、図が左右どちらのページにも来るようにする。
            for (count in 0..28 step 4) {
                val name = "vertical=$vertical count=$count"
                fun filler(count: Int) = (0 until count).joinToString("") { "第${it}段落。" + "風が吹いた。".repeat(15) + "<br/>" }
                val content = parse("""
                    <body><div class="main_text">冒頭。<br/>${filler(count)}<img width="300" height="2" src="fig1.png" alt="図"/><br/>目印の段落。<br/>${filler(9)}
                    <img width="200" height="200" src="fig3.png" alt="終わりの図"/><br/>${filler(12)}</div></body>
                """)
                assertEquals(2, content.illustrations.getValue(0).size)
                replies[url("fig1.png")] = Reply(200, png(300, 300))
                val store = IllustrationStore(content, files)
                load(store)
                val catalog = ReadingStyle(runner.targetContext, runner.targetContext.getSharedPreferences("test-style", 0))
                val values = catalog.presets[0].second + ("writing-mode" to if (vertical) "vertical-rl" else "horizontal-tb")
                fun format(columns: Int): BookViewport.Format {
                    val base = format(vertical, true).copy(width = (1180 * density).toInt(), height = (700 * density).toInt(),
                        sideInset = (32 * density).toInt(), columns = columns, gutter = (64 * density).toInt())
                    val extent = base.extent / density
                    return base.copy(style = catalog.style(values, extent).copy(pageExtent = extent))
                }
                val double = format(2)
                val single = format(1)
                val before = IllustratedText(content, double, IllustrationShapes())
                val after = IllustratedText(content, double, store.shapes)
                val alone = IllustratedText(content, single, store.shapes)
                val old = double.measure(before.sections, before.widths)
                val layout = double.measure(after.sections, after.widths, before.sections to old)
                val aloneLayout = single.measure(alone.sections, alone.widths)
                val figure = after.items[0][0].illustration.start
                val failed = after.items[0][1]
                val mark = content.sections[0].let { it.codePointCount(0, it.indexOf("目印")) }
                lateinit var view: BookViewport
                fun side(left: Float, right: Float): Boolean {
                    // ページの中に収まり、中央の余白や隣のページにかからない。
                    val page = (0..1).firstOrNull { left >= double.pageX(it) - 2 && right <= double.pageX(it) + double.textWidth + 2 }
                    assertNotNull("$name $left $right", page)
                    return page == 0
                }
                fun plates(text: IllustratedText) =
                    IllustrationPlates(runner.targetContext, text.items, store, Color.BLACK, density)
                runner.runOnMainSync {
                    view = BookViewport(runner.targetContext)
                    view.layout(0, 0, double.width, double.height)
                    view.install(before.sections, double, old, PinePosition("0", mark))
                    view.install(after.sections, double, layout, view.position, plates = plates(after))
                    assertEquals(name, mark, view.position?.offset)
                    view.found = BookRange(0, mark, mark + 2)
                    assertTrue(name, view.showsFound)
                    view.found = null
                    view.install(after.sections, double, layout, PinePosition("0", figure), plates = plates(after))
                }
                val stop = view.currentStop
                fun red(): IntArray {
                    var area = IntArray(4)
                    val deadline = System.nanoTime() + 5_000_000_000
                    do {
                        runner.runOnMainSync { area = redArea(view) }
                        if (area[2] == 0) Thread.sleep(50)
                    } while (area[2] == 0 && System.nanoTime() < deadline)
                    assertTrue("$name ${area.toList()}", area[2] - area[0] > 200 * density)
                    return area
                }
                red().let { shown.add(side(it[0].toFloat(), it[2].toFloat())) }
                // 単ページとの往復でも、図のあるページから離れない。
                repeat(2) {
                    runner.runOnMainSync {
                        view.install(alone.sections, single, aloneLayout, view.position, plates = plates(alone))
                    }
                    red()
                    runner.runOnMainSync {
                        view.install(after.sections, double, layout, view.position, plates = plates(after))
                        assertEquals(name, stop, view.currentStop)
                    }
                    red()
                }
                runner.runOnMainSync {
                    view.install(after.sections, double, layout, PinePosition("0", failed.illustration.start), plates = plates(after))
                    val step = (10 * density).toInt()
                    val hits = (step / 2 until double.width step step).flatMap { x ->
                        (step / 2 until double.height step step).map { y -> x.toFloat() to y.toFloat() }
                    }.filter { view.canRetryIllustration(it.first, it.second) }
                    val expected = failed.box.size.width * failed.box.size.height
                    assertTrue("$name ${hits.size}", hits.size * 100f in expected * .8f..expected * 1.2f)
                    retried.add(side(hits.minOf { it.first }, hits.maxOf { it.first }))
                    view.removeAllViews()
                }
                store.close()
            }
            assertEquals("vertical=$vertical", setOf(true, false), shown)
            assertEquals("vertical=$vertical", setOf(true, false), retried)
        }
    }

    @Test
    fun searchRangesMatchTextWithIllustrations() {
        val filler = (0 until 12).joinToString("") { "第${it}段落。" + "風が吹いた。".repeat(15) + "<br/>" }
        val content = parse("""
            <body><div class="main_text">$filler<img width="300" height="2" src="fig1.png" alt="目印"/><br/>目印の段落。<img width="20" height="20" src="fig2.png" alt="式"/>が続く。<br/>$filler
            <img width="200" height="200" src="fig3.png" alt="図"/><br/>終わりの段落。</div></body>
        """)
        val index = SearchIndex(content.sections)
        // 取得前、大きさが分かった後、文中の画像を代替テキストに置き換えた後。
        val sizes = mapOf(url("fig1.png") to ImageSize(300f, 300f))
        val states = listOf(IllustrationShapes(), IllustrationShapes(sizes), IllustrationShapes(sizes, setOf(url("fig2.png"))))
        for (vertical in listOf(true, false)) for (paged in listOf(true, false)) {
            val format = format(vertical, paged)
            for (shapes in states) {
                val name = "$vertical $paged ${shapes.sizes.size} ${shapes.missing.size}"
                val text = IllustratedText(content, format, shapes)
                val layout = format.measure(text.sections, text.widths)
                val source = text.sections[0]
                runner.runOnMainSync {
                    val view = BookViewport(runner.targetContext)
                    view.layout(0, 0, format.width, format.height)
                    view.install(text.sections, format, layout, null)
                    val rects = mutableMapOf<String, android.graphics.RectF>()
                    for ((query, count) in listOf("目印" to 1, "が続く" to 1, "終わりの" to 1, "第7段落" to 2)) {
                        val matches = index.find(query)
                        assertEquals(name, count, matches.size)
                        for (match in matches) {
                            val range = match.range
                            assertEquals(name, query, source.substring(source.offsetByCodePoints(0, range.start),
                                source.offsetByCodePoints(0, range.end)))
                            view.found = range
                            view.jump(range)
                            assertTrue("$name $query", view.showsFound)
                            val surface = (0 until view.childCount).map(view::getChildAt).filterIsInstance<PineTextView>().first()
                            rects[query] = surface.textRects(range.start, range.end).first()
                        }
                    }
                    // 印が画像の直後の文字に付くことを、同じ行の先頭からの距離で確かめる。
                    if (shapes.missing.isEmpty()) {
                        val first = rects.getValue("目印")
                        val next = rects.getValue("が続く")
                        val box = text.items[0][1].box.size
                        val advance = (6 * format.fontSize + if (vertical) box.height else box.width) * format.density
                        val actual = if (vertical) next.top - first.top else next.left - first.left
                        assertEquals(name, advance, actual, 3 * format.density)
                    }
                }
            }
        }
    }

    private fun redArea(view: BookViewport): IntArray {
        val image = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        image.eraseColor(Color.WHITE)
        view.draw(Canvas(image))
        val pixels = IntArray(image.width * image.height)
        image.getPixels(pixels, 0, image.width, 0, 0, image.width, image.height)
        val area = intArrayOf(Int.MAX_VALUE, Int.MAX_VALUE, 0, 0)
        for (index in pixels.indices) {
            val pixel = pixels[index]
            if (Color.red(pixel) > 200 && Color.green(pixel) < 60 && Color.blue(pixel) < 60) {
                val x = index % image.width
                val y = index / image.width
                area[0] = minOf(area[0], x); area[1] = minOf(area[1], y)
                area[2] = maxOf(area[2], x + 1); area[3] = maxOf(area[3], y + 1)
            }
        }
        return area
    }
}
