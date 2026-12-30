package dev.pine.consumer

import android.app.Activity
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.PointF
import android.os.Bundle
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import dev.pine.PineBook
import dev.pine.PineDocument
import dev.pine.PineEpub
import dev.pine.PineEpubException
import dev.pine.PinePosition
import dev.pine.PineTextView
import dev.pine.PineTextStyle
import java.io.File

class ConsumerActivity : Activity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val status = File(filesDir, "status")
        status.delete()
        val document = PineDocument(listOf("novel", "chapter")) { name ->
            assets.open("$name.xhtml").bufferedReader().use { it.readText() }
        }
        val label = dev.pine.PineLabel(this)
        val density = resources.displayMetrics.density
        val exact = View.MeasureSpec.makeMeasureSpec((100 * density).toInt(), View.MeasureSpec.EXACTLY)
        label.text = "雨の中で傘を探していた。".repeat(6)
        label.maxLines = 2
        label.measure(exact, 0)
        check(kotlin.math.abs(label.measuredHeight - 48 * density) < 2)
        label.style = PineTextStyle(writingMode = PineTextStyle.Direction.VERTICAL_RL)
        label.measure(0, exact)
        check(kotlin.math.abs(label.measuredWidth - 48 * density) < 2)
        label.style = PineTextStyle()
        label.setXhtml("<body style='writing-mode:vertical-rl;column-count:2'><p>一二三四五六七八九十十一十二十三</p></body>")
        label.measure(0, exact)
        check(kotlin.math.abs(label.measuredWidth - 48 * density) < 2)
        label.style = PineTextStyle(styleSheet = "body {writing-mode:horizontal-tb}")
        label.measure(exact, 0)
        check(kotlin.math.abs(label.measuredHeight - 48 * density) < 2)
        label.style = PineTextStyle()
        label.setXhtml("<body><table><tr><td>本文</td></tr></table></body>")
        label.measure(exact, 0)
        check(kotlin.math.abs(label.measuredHeight - 24 * density) < 2)
        label.maxLines = 0
        for (mode in listOf("horizontal-tb", "vertical-rl")) {
            label.setXhtml("<body style='writing-mode:$mode;column-count:2'><p>雨の停車場</p></body>")
            label.measure(exact, exact)
            label.layout(0, 0, label.measuredWidth, label.measuredHeight)
            check(label.renderer.nativeAccessibilityItems.any { it.label.contains("雨") })
            if (mode == "vertical-rl") label.measure(0, exact) else label.measure(exact, 0)
            check(kotlin.math.abs(label.measuredHeight - label.measuredWidth) <= 1)
        }
        // 全角なら一行に入らない長さにし、書体の palt と vpal が読めて一行に収まることを確かめる。
        val short = View.MeasureSpec.makeMeasureSpec((158 * density).toInt(), View.MeasureSpec.EXACTLY)
        for ((mode, feature) in listOf("horizontal-tb" to "palt", "vertical-rl" to "vpal")) {
            for ((settings, expected) in listOf("normal" to 48, "\"$feature\"" to
                if (android.os.Build.VERSION.SDK_INT >= 31) 24 else 48)) {
                label.style = PineTextStyle(
                    styleSheet = "body { writing-mode: $mode; font-feature-settings: $settings }",
                )
                label.setXhtml("<body><p>ノートイノートイノト</p></body>")
                val vertical = mode == "vertical-rl"
                if (vertical) label.measure(0, short) else label.measure(short, 0)
                val size = if (vertical) label.measuredWidth else label.measuredHeight
                check(kotlin.math.abs(size - expected * density) < 2) { "$mode $settings: $size" }
            }
        }
        label.style = PineTextStyle()
        label.text = ""
        label.measure(0, exact)
        check(label.measuredWidth == 0)
        val value = android.text.SpannableString("傘&雨")
        value.setSpan(android.text.style.URLSpan("https://example.org/"), 0, value.length, 33)
        val attributed = dev.pine.PineAttributedText(value)
        check(attributed.xhtml.contains("傘&amp;雨") && attributed.spanned.toString() == value.toString())
        verifySystemTextSize()
        verifyJapaneseGlyphs()
        verifyBook(intent.getBooleanExtra("vertical", false))
        verifyEpub(intent.getBooleanExtra("vertical", false))
        verifyScaledBook(intent.getBooleanExtra("vertical", false))
        verifyTableBook(intent.getBooleanExtra("vertical", false))
        val body = PineTextView(this)
        val margin = (24 * resources.displayMetrics.density).toInt()
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.WHITE)
            setPadding(margin, margin, margin, margin)
            setOnApplyWindowInsetsListener { view, insets ->
                view.setPadding(margin, margin + insets.systemWindowInsetTop, margin, margin + insets.systemWindowInsetBottom)
                insets
            }
            addView(TextView(this@ConsumerActivity).apply {
                text = "始発の傘"
                textSize = 22f
                setTextColor(Color.BLACK)
                setPadding(0, 0, 0, margin)
            })
            addView(body, LinearLayout.LayoutParams(-1, 0, 1f))
        }
        setContentView(column)
        intent.getStringExtra("notes")?.let { stop ->
            kotlin.concurrent.thread {
                NotesCheck(this, body, intent.getBooleanExtra("vertical", false)).run(stop)
                status.writeText("passed")
            }
            return
        }
        fun checkPages() {
            body.text = "一&二<三>\n\n四\n\n五\n\n六"
            body.afterLayout {
                check(body.renderer.nativeAccessibilityItems.any { it.label == "一&二<三>" })
                check(body.renderer.nativeAccessibilityItems.any { it.label == "六" && it.y == 72f })
                body.style = PineTextStyle()
                verifyLongLink(body) {
                    body.show(document, PinePosition("chapter"))
                    verify(body, document, status)
                }
            }
        }
        fun start() {
            body.style = PineTextStyle(pageExtent = 72f, orphans = 2, widows = 2)
            val raw = "一\u000c&二<三>"
            fun checkText() {
                check(body.renderer.nativeAccessibilityItems.any {
                    it.label == raw && it.sourceStart == 0 && it.sourceEnd == raw.length
                })
            }
            body.text = raw
            body.afterLayout {
                checkText()
                body.setMarkdown(raw)
                body.afterLayout {
                    checkText()
                    checkPages()
                }
            }
        }
        fun loadSample(index: Int) {
            val chapters = listOf("001", "055", "110")
            if (index == chapters.size) {
                start()
                return
            }
            val book = PineDocument(chapters) { name -> File(dataDir, "$name.xhtml").readText() }
            val id = chapters[index]
            body.show(book, PinePosition(id))
            body.afterLayout {
                check(!body.renderer.nativeAccessibilityItems.isEmpty() && body.position?.chapter == id)
                loadSample(index + 1)
            }
        }
        if (intent.getBooleanExtra("chapters", false)) loadSample(0)
        else {
            start()
        }
    }

    /** 端末の言語に日本語がなくても、本文は日本語の字形で表示する。 */
    private fun verifyJapaneseGlyphs() {
        val density = resources.displayMetrics.density
        val side = (120 * density).toInt()
        val exact = View.MeasureSpec.makeMeasureSpec(side, View.MeasureSpec.EXACTLY)
        fun image(draw: (Canvas) -> Unit) =
            Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888).also { draw(Canvas(it)) }
        fun body(direction: PineTextStyle.Direction) = image { canvas ->
            val view = PineTextView(this)
            view.style = PineTextStyle(writingMode = direction)
            view.setXhtml("<body><p>直<ruby>骨<rt>直</rt></ruby>、海。</p></body>")
            view.measure(exact, exact)
            view.layout(0, 0, side, side)
            view.draw(canvas)
        }
        fun plain() = image { canvas ->
            canvas.drawText("直", 0f, side / 2f, android.graphics.Paint().apply { textSize = 24 * density })
        }
        val original = android.os.LocaleList.getDefault()
        try {
            val (japanese, english) = listOf("ja-JP", "en-US").map { tag ->
                android.os.LocaleList.setDefault(android.os.LocaleList.forLanguageTags(tag))
                plain() to PineTextStyle.Direction.entries.map(::body)
            }
            // 言語を指定しない文字が変わらなければ、この確認は何も確かめたことにならない。
            check(!japanese.first.sameAs(english.first)) { "the default locale does not affect glyphs" }
            japanese.second.zip(english.second).forEachIndexed { index, (expected, actual) ->
                check(expected.sameAs(actual)) { "${PineTextStyle.Direction.entries[index]}: glyphs depend on the locale" }
            }
        } finally {
            android.os.LocaleList.setDefault(original)
        }
    }

    /** 端末や画面の設定は変えず、この確認だけに使う Context のフォント倍率を変える。 */
    @Suppress("DEPRECATION")
    private fun verifySystemTextSize() {
        val config = Configuration(resources.configuration).apply { fontScale = 1f }
        val context = createConfigurationContext(config)
        val density = context.resources.displayMetrics.density
        val side = (300 * density).toInt()
        val exact = View.MeasureSpec.makeMeasureSpec(side, View.MeasureSpec.EXACTLY)
        fun select(scale: Float, vararg views: View) {
            config.fontScale = scale
            context.resources.updateConfiguration(config, null)
            views.forEach { it.dispatchConfigurationChanged(config) }
        }
        fun PineTextView.arrange() {
            measure(exact, exact)
            layout(0, 0, side, side)
        }
        for (direction in PineTextStyle.Direction.entries) {
            select(1f)
            val vertical = direction == PineTextStyle.Direction.VERTICAL_RL
            val style = PineTextStyle(writingMode = direction)
            fun extent(label: dev.pine.PineLabel): Int {
                if (vertical) label.measure(0, exact) else label.measure(exact, 0)
                return if (vertical) label.measuredWidth else label.measuredHeight
            }
            val fixed = dev.pine.PineLabel(context)
            val title = dev.pine.PineLabel(context)
            fixed.style = style
            title.style = style.copy(followsSystemTextSize = true)
            listOf(fixed, title).forEach { it.text = "雨の中で傘を探していた。" }
            // 章を指定しない本文でも、読んでいた位置を保つ。
            val body = PineTextView(context)
            body.style = title.style
            body.text = "雨の中で傘を探していた。".repeat(200)
            body.arrange()
            val initial = extent(title)
            check(initial == extent(fixed))
            val distance = (500 * density).toInt()
            if (vertical) body.horizontalScrollView.scrollBy(-distance, 0) else body.scrollView.scrollBy(0, distance)
            fun offset() = body.renderer.nativeAccessibilityItems.filter {
                val x = it.x * density - body.horizontalScrollView.scrollX
                val y = it.y * density - body.scrollView.scrollY
                x < side - 1 && x + it.width * density > 1 && y < side - 1 && y + it.height * density > 1
            }.minOf { it.sourceStart }
            val anchor = offset()
            check(anchor > 100)
            for (scale in listOf(2f, 0.85f, 1.5f)) {
                select(scale, fixed, title, body)
                body.arrange()
                check(offset() in anchor - 40..anchor) { "$direction $scale: $anchor ${offset()}" }
                check(extent(fixed) == initial)
                check(if (scale < 1f) extent(title) <= initial else extent(title) > initial)
            }
            select(1f, fixed, title, body)
            body.arrange()
            check(extent(title) == initial && offset() in anchor - 40..anchor)
        }

        // Android 14 以降は大きい文字ほど倍率が下がる。段落も見出しも本文の倍率で拡大する。
        select(2f)
        val metrics = context.resources.displayMetrics
        val small = PineTextStyle.systemTextScale(12f, metrics)
        val large = PineTextStyle.systemTextScale(32f, metrics)
        check(kotlin.math.abs(small - 2f) < 0.01f)
        check(if (android.os.Build.VERSION.SDK_INT >= 34) large < 1.5f else kotlin.math.abs(large - 2f) < 0.01f)
        val source = "<body><p>雨</p></body>"
        for ((size, scale) in listOf(12 to small, 32 to large)) {
            // 本文の大きさが CSS だけで決まるときも、その大きさに対する倍率を使う。
            val style = PineTextStyle(styleSheet = "body{font-size:$size}", followsSystemTextSize = true)
            check(runCatching { style.measureXhtml(source, 300f, 300f, density) }.isFailure)
            val height = style.resolvingSystemTextSize(metrics).measureXhtml(source, 300f, 300f, density).y
            check(kotlin.math.abs(height - size * 1.5f * scale) < 0.1f) { "$size $height" }
        }
        // 同じ設定の Resources は共有されるため、後の確認に倍率を残さない。
        select(1f)
    }

    private fun verifyLongLink(body: PineTextView, done: () -> Unit) {
        val link = "海辺の道を歩いた。".repeat(360)
        val html = "<body style='writing-mode:horizontal-tb'><p><a href='https://example.org/'>$link</a></p></body>"
        body.show(html, PineDocument.Format.XHTML, PinePosition("link"))
        body.afterLayout {
            val y = (body.renderer.contentHeight - body.height) / 2
            body.scrollView.scrollTo(0, y)
            val middle = checkNotNull(body.position)
            check(middle.offset > 500)
            body.show(html, PineDocument.Format.XHTML, middle)
            body.afterLayout {
                check(kotlin.math.abs(body.scrollView.scrollY - y) <= 24 * resources.displayMetrics.density)
                check(body.position == middle)
                // 章の原文位置を変えずに組み方向だけを切り替える。
                body.show(html.replace("horizontal-tb", "vertical-rl  "), PineDocument.Format.XHTML, middle)
                body.afterLayout {
                    check(middle.offset - checkNotNull(body.position).offset in 0..63)
                    check(body.renderer.nativeAccessibilityItems.any { it.sourceStart < 100 && it.sourceEnd > 3000 })
                    done()
                }
            }
        }
    }

    private fun verify(body: PineTextView, document: PineDocument, status: File) {
        val preferences = getSharedPreferences("pine", MODE_PRIVATE)
        body.afterLayout {
            val extent = body.renderer.contentHeight - body.height
            check(extent > 0)
            body.scrollView.scrollTo(0, extent / 2)
            val position = checkNotNull(body.position)
            check(position.offset > 0)
            position.save(preferences, "consumer-v1")
            body.show(document, PinePosition("novel"))
            body.afterLayout {
                val saved = checkNotNull(PinePosition.load(preferences, "consumer-v1"))
                check(saved == position)
                body.show(document, saved)
                body.afterLayout {
                    check(body.scrollView.scrollY > 0)
                    if (intent.getBooleanExtra("vertical", false)) {
                        val columns = document.sourceFor("chapter").replace("<body>", "<body style='writing-mode:vertical-rl'>")
                        body.show(columns, PineDocument.Format.XHTML, saved)
                        body.afterLayout {
                            val x = body.getChildAt(0).scrollX
                            val scale = resources.displayMetrics.density
                            check(body.renderer.nativeAccessibilityItems.any {
                                it.sourceStart <= saved.offset && it.sourceEnd > saved.offset &&
                                    (it.x + it.width) * scale > x && it.x * scale < x + body.width
                            })
                            body.setXhtml(columns)
                            body.afterLayout {
                                val start = body.getChildAt(0).scrollX
                                check(start > 0)
                                check(body.renderer.nativeAccessibilityItems.any {
                                    it.label.contains("始発") && (it.x + it.width) * scale > start
                                })
                                verifyStyle(body, document, status)
                            }
                        }
                    } else {
                        body.show(document, PinePosition("chapter"))
                        body.afterLayout {
                            check(body.renderer.nativeAccessibilityItems.isNotEmpty())
                            verifyStyle(body, document, status)
                        }
                    }
                }
            }
        }
    }

    private fun verifyStyle(body: PineTextView, document: PineDocument, status: File) {
        val vertical = intent.getBooleanExtra("vertical", false)
        body.style = PineTextStyle(
            styleSheet = "body { font-size: 18px; line-height: 1.75; color: #192436 }",
            pageExtent = (if (vertical) body.width else body.height) / resources.displayMetrics.density,
            alignment = PineTextStyle.Alignment.JUSTIFY,
            lineBreak = PineTextStyle.LineBreak.STRICT,
            lineOpeningBracket = PineTextStyle.Opening.FLUSH,
            paragraphOpeningBracket = PineTextStyle.Opening.FLUSH,
            punctuationSpacing = PineTextStyle.Punctuation.COMPRESS_ADJACENT,
            mixedSpacing = 0.125f,
            ruby = PineTextStyle.Ruby(fontScale = 0.45f, gap = 0.04f),
            writingMode = if (vertical) PineTextStyle.Direction.VERTICAL_RL else PineTextStyle.Direction.HORIZONTAL,
        )
        body.setXhtml("<body><p>星<ruby>空<rt>そら</rt></ruby>と<span data-pine-tcy='true'>12</span>。</p><p>終</p></body>")
        body.afterLayout {
            val dp = resources.displayMetrics.density
            val start = PointF(if (vertical) body.width - 14 * dp else 8 * dp, 12 * dp)
            val end = PointF(if (vertical) body.width - 46 * dp else 8 * dp, (if (vertical) 12 else 45) * dp)
            check(body.selectText(end, start))
            check(body.selectedText == "星空と12。\n終") { body.selectedText ?: "no selection" }
            val widget = body.getChildAt(body.childCount - 1) as TextView
            check(widget.isTextSelectable && widget.hasSelection())
            check(widget.text.toString() == body.selectedText)
            check(body.selectText(start, start))
            val selected = body.getChildAt(body.childCount - 1) as TextView
            check(selected.onTextContextMenuItem(android.R.id.selectAll))
            check(body.selectedText == "星空と12。\n終")
            body.isSelectable = false
            check(body.selectedText == null && !body.selectText(start, end))
            body.isSelectable = true
            check(body.selectText(start, end))
            verifyRects(body, vertical) {
                val paged = body.style
                body.style = paged.copy(pageExtent = null)
                body.setXhtml("<body><ul><li>甲</li><li>乙</li></ul></body>")
                body.afterLayout {
                    val first = PointF(if (vertical) start.x else 32 * dp, start.y)
                    check(body.selectText(first, first))
                    val list = body.getChildAt(body.childCount - 1) as TextView
                    check(list.onTextContextMenuItem(android.R.id.selectAll))
                    check(body.selectedText == "甲\n乙") { body.selectedText ?: "no list selection" }
                    verifyChapter(body, document, status, vertical, paged)
                }
            }
        }
    }

    // 文字参照やルビの読みを含む原文の位置から、表示した文字だけの矩形を得る。
    private fun verifyRects(body: PineTextView, vertical: Boolean, done: () -> Unit) {
        val source = "<body><p>傘&amp;雨<ruby>空<rt>そら</rt></ruby>と海</p></body>"
        body.setXhtml(source)
        body.afterLayout {
            val dp = resources.displayMetrics.density
            val marks = body.textRects(source.indexOf("雨"), source.indexOf("と"))
            check(marks.size == 1) { marks }
            val origin = checkNotNull(body.readingPoint(source.indexOf("傘")))
            val lead = (if (vertical) marks[0].top - origin.y else marks[0].left) / dp
            val length = (if (vertical) marks[0].height() else marks[0].width()) / dp
            check(kotlin.math.abs(length - 36) < 4 && lead > 18 && lead < 40) { "$marks $origin" }
            check(body.textRects(source.indexOf("そら"), source.indexOf("</rt>")).isEmpty())
            done()
        }
    }

    private fun verifyChapter(body: PineTextView, document: PineDocument, status: File, vertical: Boolean, paged: PineTextStyle) {
        body.setXhtml(document.sourceFor("chapter"))
        body.style = paged
        check(body.selectedText == null)
        body.afterLayout {
            check(body.renderer.nativeAccessibilityItems.any { item ->
                item.label.contains("始発") && kotlin.math.abs((if (vertical) item.width else item.height) - 31.5f) < 0.1f
            })
            if (intent.getBooleanExtra("columns", false)) {
                body.setXhtml(assets.open("columns.xhtml").bufferedReader().use { it.readText() })
                body.afterLayout {
                    check(body.renderer.nativeAccessibilityItems.any { it.label.contains("旧港の東") })
                    status.writeText("passed")
                }
            } else {
                status.writeText("passed")
            }
        }
    }

    private fun verifyEpub(vertical: Boolean) {
        fun file(name: String) = File(filesDir, "$name.epub")
        fun reason(open: () -> Unit) = try {
            open()
            null
        } catch (error: PineEpubException) {
            error.reason
        }
        check(reason { PineEpub(file("outside")) } == PineEpubException.Reason.INVALID)
        check(reason { PineEpub(file("broken")) } == PineEpubException.Reason.INVALID)
        check(reason { PineEpub(file("encrypted")) } == PineEpubException.Reason.ENCRYPTED)
        check(reason { PineEpub(file("none")) } == PineEpubException.Reason.UNREADABLE)

        val source = file(if (vertical) "vertical" else "horizontal")
        val epub = PineEpub(source)
        check(epub.metadata.title == "雨の停車場" && epub.metadata.creators == listOf("山田 灯"))
        check(epub.metadata.publisher == null && epub.metadata.identifier == "urn:uuid:rain")
        check(epub.pageProgression == PineEpub.PageProgression.RTL)
        val ids = listOf("cover", "一", "two").map { "OEBPS/text/$it.xhtml" }
        check(epub.chapters == ids.map { PineEpub.Chapter(it, true) } && epub.document.chapters == ids)
        check(epub.toc.map { it.title } == listOf("始発の傘", "第二部", "停車場"))
        check(epub.toc.map { it.level } == listOf(0, 0, 1))
        PineEpub(source.readBytes()).use { check(it.toc == epub.toc) }
        check(epub.cover == "OEBPS/image/red.png")
        check(epub.image(epub.cover!!, 100)!!.let { it.width == 100 && it.height == 50 })
        check(epub.image(epub.cover!!)!!.let { it.width == 400 && it.height == 200 })

        val density = resources.displayMetrics.density
        val width = (300 * density).toInt()
        val height = (400 * density).toInt()
        val view = PineTextView(this)
        fun layout() {
            view.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
            view.layout(0, 0, width, height)
        }
        /** 赤い画像が、元の縦横比のまま見えているか。 */
        fun checkImage(note: String) {
            layout()
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            view.draw(Canvas(bitmap))
            val pixels = IntArray(width * height)
            bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
            val red = pixels.indices.filter { Color.red(pixels[it]) > 150 && Color.green(pixels[it]) < 90 }
            check(red.isNotEmpty()) { "$note: no image" }
            val across = red.maxOf { it % width } - red.minOf { it % width } + 1
            val down = red.last() / width - red.first() / width + 1
            check(across > 100 * density && kotlin.math.abs(across - down * 2) < 4) { "$note: $across x $down" }
        }
        view.show(epub.document, PinePosition(ids[0]))
        checkImage("cover")
        // 書式を替えて組み直しても、同じ章の画像を表示し続ける。
        view.style = PineTextStyle(fontSize = 20f)
        checkImage("restyled cover")
        view.show(epub.document, PinePosition(ids[1]))
        layout()
        check(view.renderer.imageProvider?.bitmapForAsset(0) == null)
        check(view.renderer.nativeAccessibilityItems.any { it.label == "始発の傘" })

        val station = checkNotNull(epub.positionOf(epub.toc[2]))
        check(station.chapter == ids[2] && epub.positionOf(epub.toc[1]) == null)
        check(epub.document.sourceFor(ids[2]).let {
            it.substring(it.offsetByCodePoints(0, station.offset)).startsWith("停車場")
        })
        check(epub.positionOfLink("OEBPS/text/two.xhtml#station") == station)
        check(epub.positionOfLink("OEBPS/text/一.xhtml#none") == PinePosition(ids[1]))
        check(epub.positionOfLink("https://example.org/") == null)

        // 区切り線や、紙面に収まらない表を含む本でも、全章のページ番号を作れる。
        PineBook(epub.document, width = width, height = height, density = density).use { book ->
            check(book.isRightBound == vertical && book.page(0)!!.position.chapter == ids[0])
            view.show(book, 0)
            checkImage("first page")
            view.show(book, checkNotNull(book.pageNumber(station)))
            layout()
            check(view.renderer.nativeAccessibilityItems.any { it.label.contains("停車場") })
            view.show(book, book.pageCount - 1)
            checkImage("last page")
        }

        // 一章が読めなくても、残りの章は続けて読める。
        PineEpub(file("difficult")).use { difficult ->
            val deep = "OEBPS/text/deep.xhtml"
            val wide = "OEBPS/text/wide.xhtml"
            val chain = "OEBPS/text/chain.xhtml"
            PineBook(difficult.document, width = width, height = height, density = density).use { book ->
                check(book.failedChapters.keys == setOf(deep, wide))
                val error = book.failedChapters[deep]
                check(error is PineEpubException && error.reason == PineEpubException.Reason.TOO_LARGE)
                val notice = checkNotNull(book.pageNumber(PinePosition(deep)))
                fun words() = view.renderer.nativeAccessibilityItems.joinToString("") { it.label }
                view.show(book, notice)
                layout()
                check(words().contains("表示できません"))
                check(book.page(notice)!!.isVertical && book.page(notice + 1)!!.position.chapter == wide)
                view.show(book, notice + 1)
                layout()
                check(words().contains("表示できません"))
                check(book.page(notice + 2)!!.position.chapter == chain)
                view.show(book, notice + 2)
                layout()
                check(words().contains("雨量0"))
                view.show(book, checkNotNull(book.pageNumber(PinePosition(ids[2]))) - 1)
                layout()
                check(words().contains("雨量79"))
                view.show(book, book.pageCount - 1)
                checkImage("after a failed chapter")
                book.replaceChapter(deep, "<html><body><p>直した章</p></body></html>")
                check(book.failedChapters.keys == setOf(wide))
            }
            check(reason { view.show(difficult.document, PinePosition(deep)) } == PineEpubException.Reason.TOO_LARGE)
            view.text = ""
        }
        // 文書の画像から離れたら、アプリが設定したものに戻す。
        val own = dev.pine.sample.PineNativeTextView.ImageProvider { null }
        view.renderer.imageProvider = own
        view.show(epub.document, PinePosition(ids[0]))
        view.style = view.style.copy(fontSize = 21f)
        view.show(epub.document, PinePosition(ids[2]))
        check(view.renderer.imageProvider !== own)
        view.text = "本の外"
        check(view.renderer.imageProvider === own)
        view.show(epub.document, PinePosition(ids[0]))
        layout()

        List(4) {
            kotlin.concurrent.thread {
                for (id in ids) check(epub.document.sourceFor(id).contains("<style>"))
                check(epub.data("OEBPS/image/red.png").size > 100)
            }
        }.forEach { it.join() }
        check(reason { epub.data("none") } == PineEpubException.Reason.NOT_FOUND)
        epub.close()
        epub.close()
        check(runCatching { epub.data(ids[0]) }.exceptionOrNull() is IllegalStateException)
        // 閉じた後に再描画が起きても、異常終了しない。
        view.draw(Canvas(Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)))
    }

    /** 文字を拡大しても、通しページの番号と表示する本文が一致する。 */
    private fun verifyScaledBook(vertical: Boolean) {
        val open = "<body style='writing-mode:${if (vertical) "vertical-rl" else "horizontal-tb"}'>"
        val paragraph = "<p>雨の<ruby>停車場<rt>ていしゃば</rt></ruby>で、傘を探す人がいた。</p>"
        // 表の章は最大の倍率では収まらず、番号の計算と表示の両方で倍率を下げる。
        val table = "<table><tr>" + "<td>雨</td>".repeat(8) + "</tr></table>"
        val sources = mapOf("text" to "$open<h2>春</h2>${paragraph.repeat(20)}</body>",
            "table" to open + (paragraph + table).repeat(12) + "</body>")
        val document = PineDocument(listOf("text", "table")) { sources.getValue(it) }
        val density = resources.displayMetrics.density
        val width = (300 * density).toInt() + 1
        val height = (300 * density).toInt() + 1
        val view = PineTextView(this)
        fun layout() {
            view.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
            view.layout(0, 0, width, height)
        }
        layout()
        val follows = PineTextStyle(followsSystemTextSize = true)
        check(runCatching { PineBook(document, follows, width, height, density) }.isFailure)
        for (sheet in listOf(null, "body{column-count:2;column-gap:0.5em}")) {
            val counts = listOf(1f, 1.5f, 2f).map { scale ->
                val config = Configuration(resources.configuration).apply { fontScale = scale }
                val style = follows.copy(styleSheet = sheet)
                    .resolvingSystemTextSize(createConfigurationContext(config).resources.displayMetrics)
                PineBook(document, style, width, height, density).use { book ->
                    for (number in 0 until book.pageCount) {
                        view.show(book, number)
                        if (view.isLayoutRequested) layout()
                        // 表の行は先頭のセルより前のタグから始まるため、位置ではなくページ番号で比べる。
                        val shown = checkNotNull(view.positionIn(android.graphics.Rect(3, 3, width - 3, height - 3)))
                        check(book.pageNumber(shown) == number) { "$scale $number: $shown" }
                    }
                    book.pageCount
                }
            }
            check(counts[0] < counts[1] && counts[1] < counts[2]) { "$counts" }
        }
    }

    private fun verifyBook(vertical: Boolean) {
        val paragraph = "<p>雨の<ruby>停車場<rt>ていしゃば</rt></ruby>で、傘&amp;<b>帽子</b>を探す人がいた。</p>"
        fun chapter(count: Int, title: String) =
            "<body style='writing-mode:${if (vertical) "vertical-rl" else "horizontal-tb"}'><h2>$title</h2>" +
                paragraph.repeat(count) + "</body>"
        val sources = mapOf("a" to chapter(40, "春"), "blank" to "<body/>", "b" to chapter(30, "夏"), "c" to chapter(5, "秋"))
        val document = PineDocument(listOf("a", "blank", "b", "c")) { sources.getValue(it) }
        val density = resources.displayMetrics.density
        // dp に割り切れない幅でも、ページの位置が章末までずれないことを確かめる。
        val width = (300 * density).toInt() + 1
        val height = (420 * density).toInt() + 1
        val style = PineTextStyle(fontSize = 18f, alignment = PineTextStyle.Alignment.JUSTIFY)

        // 画面を止めずに全章を組める。採寸の処理は組版したスレッドだけで動く。
        var made: Result<PineBook>? = null
        kotlin.concurrent.thread { made = runCatching { PineBook(document, style, width, height, density) } }.join()
        val book = made!!.getOrThrow()

        val view = PineTextView(this)
        fun layout(extra: Int = 0) {
            view.measure(View.MeasureSpec.makeMeasureSpec(width + extra, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
            view.layout(0, 0, width + extra, height)
        }
        layout()
        val inside = android.graphics.Rect(3, 3, width - 3, height - 3)
        fun checkPages() {
            for (number in 0 until book.pageCount) {
                val page = checkNotNull(book.page(number))
                check(page.number == number && page.isVertical == vertical)
                check(book.pageNumber(page.position) == number)
                view.show(book, number)
                if (view.isLayoutRequested) {
                    check(view.position == page.position)
                    layout()
                }
                val shown = view.positionIn(inside)
                check(shown == page.position) { "page $number: $shown != ${page.position}" }
            }
        }
        checkPages()
        val count = book.pageCount
        check(count > 6 && book.page(count) == null && book.page(-1) == null)
        check(book.pageNumber(PinePosition("blank")) == null && book.pageNumber(PinePosition("unknown")) == null)

        check(book.isRightBound == vertical)
        val spread = checkNotNull(book.spread(3))
        check(spread == if (vertical) PineBook.Spread(3, 2) else PineBook.Spread(2, 3))
        check(book.spread(2, !vertical) == PineBook.Spread(spread.right, spread.left))
        check(book.spread(count) == null)
        // 見開きは章の境目をまたいでも一組になる。
        val boundary = checkNotNull(book.pageNumber(PinePosition("b")))
        check(book.page(boundary - 1)?.position?.chapter == "a" && book.page(boundary)?.numberInChapter == 0)

        // 組版中も直前の結果を参照できる。
        val last = PinePosition("c")
        val before = checkNotNull(book.pageNumber(last))
        var failure: Throwable? = null
        val editing = kotlin.concurrent.thread {
            failure = runCatching {
                for (lines in listOf(70, 60, 80)) book.replaceChapter("a", chapter(lines, "改稿"))
            }.exceptionOrNull()
        }
        while (editing.isAlive) checkNotNull(book.pageNumber(last))
        editing.join()
        failure?.let { throw it }
        val after = checkNotNull(book.pageNumber(last))
        check(after > before && book.pageCount == count + after - before)
        checkPages()
        fun checkEdited() {
            view.show(book, 0)
            layout()
            check(view.renderer.nativeAccessibilityItems.any { it.label.contains("改稿") })
        }
        checkEdited()

        val pages = List(book.pageCount) { book.page(it) }
        check(runCatching { book.replaceChapter("a", "<body><p>閉じていない") }.isFailure)
        check(List(book.pageCount) { book.page(it) } == pages)
        view.show(book, boundary)
        layout()
        checkEdited()

        // 寸法の異なるビューでは、番号と違う本文を表示せずエラーにする。
        layout(20)
        check(runCatching { view.show(book, 0) }.exceptionOrNull() is IllegalArgumentException)

        // 背景で組版している間に閉じても、解放済みの領域へ書き込まない。
        val replacing = kotlin.concurrent.thread {
            failure = runCatching {
                while (true) book.replaceChapter("b", chapter(60, "差替"))
            }.exceptionOrNull()
        }
        Thread.sleep(30)
        book.close()
        book.close()
        replacing.join()
        check(failure is IllegalStateException)
        check(runCatching { book.pageCount }.exceptionOrNull() is IllegalStateException)
    }

    /** 結合セルのまとまりが次のページへ移っても、番号と画面の本文がずれないことを確かめる。 */
    private fun verifyTableBook(vertical: Boolean) {
        val rows = "<tr><td rowspan='2'>停車場</td><td>傘</td></tr><tr><td>帽子</td></tr>" +
            "<tr><td colspan='2'>人がいた<table><tr><td>朝</td><td>夜</td></tr></table></td></tr>"
        val source = "<body style='writing-mode:${if (vertical) "vertical-rl" else "horizontal-tb"}'><table>" +
            rows.repeat(20) + "</table></body>"
        val document = PineDocument(listOf("table", "next")) { if (it == "table") source else "<body><p>次</p></body>" }
        val density = resources.displayMetrics.density
        val width = (300 * density).toInt() + 1
        val height = (420 * density).toInt() + 1
        val book = PineBook(document, PineTextStyle(), width, height, density)
        val view = PineTextView(this)
        fun layout() {
            view.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
            view.layout(0, 0, width, height)
        }
        layout()
        check(book.pageCount > 4)
        for (number in 0 until book.pageCount) {
            view.show(book, number)
            layout()
            val shown = checkNotNull(view.positionIn(android.graphics.Rect(3, 3, width - 3, height - 3)))
            check(book.pageNumber(shown) == number) { "table page $number: $shown" }
        }
        book.close()
    }

    private fun View.afterLayout(action: () -> Unit) {
        val listener = object : android.view.ViewTreeObserver.OnGlobalLayoutListener {
            override fun onGlobalLayout() {
                viewTreeObserver.removeOnGlobalLayoutListener(this)
                post { action() }
            }
        }
        viewTreeObserver.addOnGlobalLayoutListener(listener)
    }
}
