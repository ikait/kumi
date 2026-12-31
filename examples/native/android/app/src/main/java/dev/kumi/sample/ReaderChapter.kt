package dev.kumi.sample

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import dev.kumi.KumiNativeRenderer
import dev.kumi.KumiNativeRenderer.DrawEvent
import dev.kumi.KumiNativeTextView

internal class ReaderSelection {
    external fun fragments(content: ByteArray, width: Float, height: Float,
                           shaper: KumiNativeRenderer.HostShaper): FloatArray
}

// 計測用の長文は同じ章を繰り返す。行番号を章内に戻し、描画命令の複製を避ける。
internal class ReaderChapter(
    source: String,
    val width: Float,
    height: Float,
    density: Float,
    val options: ReaderOptions,
) {
    private class Piece(val rect: RectF, val text: String, val event: DrawEvent, var start: Int = 0)
    private class Line {
        val pieces = mutableListOf<Piece>()
        val ruby = mutableListOf<DrawEvent.Ruby>()
        var start = 0
        var text = ""
    }
    private val lines = mutableListOf<Line>()
    private val paragraphEnds = mutableSetOf<Int>()
    private val pitch = options.pitch
    private val vertical = options.vertical
    private val highlight = Paint().apply { color = 0x5032b7b2 }
    private val bytes = source.toByteArray()
    private val shaper = KumiNativeRenderer.AndroidPaintHostShaper(density)
    private val selectionRects by lazy {
        val rects = ReaderSelection().fragments(bytes, width, height, shaper)
        (rects.indices step 4).mapTo(HashSet()) { i ->
            RectF(rects[i], rects[i + 1], rects[i] + rects[i + 2], rects[i + 1] + rects[i + 3])
        }
    }
    val lineCount get() = lines.size
    val totalLines get() = lineCount * options.count
    var length = 0
        private set

    init {
        val renderer = KumiNativeRenderer()
        val sink = KumiNativeRenderer.RecordingDrawSink()
        val handle = renderer.layoutSource(bytes, KumiNativeRenderer.SOURCE_FORMAT_XHTML, width, height, shaper)
        try {
            val overflow = renderer.leftOverflow(handle)
            renderer.drawVisible(handle, -overflow, 0f, width + overflow,
                maxOf(height, renderer.contentHeight(handle)), sink)
        } finally {
            renderer.freeLayout(handle)
        }

        fun line(x: Float, y: Float, w: Float): Line {
            val distance = if (vertical) width - (x + w) else y
            val index = (distance / pitch).toInt().coerceAtLeast(0)
            while (lines.size <= index) lines.add(Line())
            return lines[index]
        }
        for (event in sink.events) {
            when (event) {
                is DrawEvent.TextRun -> with(event) {
                    line(x, y, this.width).pieces.add(Piece(RectF(x, y, x + this.width, y + this.height), text, this))
                }
                is DrawEvent.InlineAtom -> with(event) {
                    line(x, y, this.width).pieces.add(Piece(RectF(x, y, x + this.width, y + this.height), text, this))
                }
                is DrawEvent.Ruby -> with(event) { line(baseX, baseY, baseWidth).ruby.add(this) }
                is DrawEvent.Image -> Unit
            }
        }
        for (line in lines) {
            line.start = length
            line.pieces.sortBy { if (vertical) it.rect.top else it.rect.left }
            line.text = buildString {
                for (piece in line.pieces) {
                    piece.start = this@ReaderChapter.length + length
                    append(piece.text)
                }
            }
            length += line.text.length
        }
        check(length > 0)
        val tags = Regex("<rt>.*?</rt>|<[^>]+>|[\\r\\n]")
        var end = 0
        for (p in source.split("</p>")) {
            end += p.replace(tags, "").length
            paragraphEnds.add(end)
        }
    }

    fun offset(row: Int) = row / lineCount * length + lines[row % lineCount].start

    fun rowAt(offset: Int): Int {
        val n = offset.coerceIn(0, length * options.count - 1)
        return n / length * lineCount + lines.indexOfLast { it.start <= n % length }
    }

    fun lineText(row: Int) = lines[row % lineCount].text

    fun text(range: IntRange): String = buildString {
        if (range.isEmpty()) return@buildString
        for (row in rowAt(range.first)..rowAt(range.last)) {
            val start = offset(row)
            if (lineText(row).isEmpty()) continue
            val local = start % this@ReaderChapter.length
            if (start > range.first && (local == 0 || local in paragraphEnds)) append('\n')
            val line = lineText(row)
            append(line, maxOf(0, range.first - start), minOf(line.length, range.last + 1 - start))
        }
    }

    fun character(row: Int, distance: Float): Int {
        val line = lines[row % lineCount]
        for (piece in line.pieces) {
            val r = piece.rect
            val ratio = if (vertical) (distance - r.top) / r.height() else (distance - r.left) / r.width()
            if (ratio < 1) return row / lineCount * length + piece.start + maxOf(0, (ratio * piece.text.length).toInt())
        }
        return offset(row) + maxOf(0, line.text.length - 1)
    }

    fun draw(row: Int, sink: KumiNativeTextView, selection: IntRange?, canvas: Canvas) {
        val line = lines[row % lineCount]
        for (piece in line.pieces) {
            if (selection != null) {
                val start = row / lineCount * length + piece.start
                val count = piece.text.length
                val lo = maxOf(0, selection.first - start)
                val hi = minOf(count, selection.last + 1 - start)
                val r = piece.rect
                if (hi > lo && r in selectionRects) {
                    when {
                        piece.event is DrawEvent.InlineAtom -> canvas.drawRect(r, highlight)
                        vertical -> canvas.drawRect(r.left, r.top + r.height() * lo / count, r.right,
                            r.top + r.height() * hi / count, highlight)
                        else -> canvas.drawRect(r.left + r.width() * lo / count, r.top,
                            r.left + r.width() * hi / count, r.bottom, highlight)
                    }
                }
            }
            when (val event = piece.event) {
                is DrawEvent.TextRun -> with(event) {
                    sink.drawTextRun(sectionId, chunkId, text, fontFamily, x, y, this.width, this.height, baseline,
                        fontSize, fontWeight, lineHeight, colorRgba, writingMode)
                }
                is DrawEvent.InlineAtom -> with(event) {
                    sink.drawInlineAtom(sectionId, chunkId, kind, text, fontFamily, x, y, this.width, this.height,
                        fontSize, fontWeight, lineHeight, colorRgba, writingMode)
                }
                else -> Unit
            }
        }
        for (ruby in line.ruby) with(ruby) {
            sink.drawRuby(sectionId, chunkId, text, fontFamily, baseX, baseY, baseWidth, baseHeight,
                rubyX, rubyY, rubyWidth, rubyHeight, fontSize, fontWeight, lineHeight, colorRgba, writingMode)
        }
    }
}
