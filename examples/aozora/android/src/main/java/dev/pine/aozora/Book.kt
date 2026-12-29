package dev.pine.aozora

import android.content.Context
import dev.pine.PinePosition
import android.util.Xml
import org.json.JSONObject
import org.xmlpull.v1.XmlPullParser
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.text.Normalizer

data class Book(val row: String) {
    private val fields = row.split('\t')
    val id = fields[0]
    val title = fields[1]
    val author = fields[2]
    val edition = fields[3]
    val terms = fields[4]
    private val path = fields[5]
    val revision = fields[7]
    val key = "aozora-$id-$revision"
    val rank = fields[8].toInt()

    companion object {
        fun catalog(context: Context): List<Book> =
            context.assets.open("catalog.tsv").bufferedReader().useLines { lines -> lines.map(::Book).toList() }

        fun query(text: String): List<String> =
            Normalizer.normalize(text, Normalizer.Form.NFKC).lowercase()
                .map { if (it in 'ァ'..'ヶ') it - 96 else it }.joinToString("")
                .split(Regex("\\s+")).filter { it.isNotBlank() }
    }

    fun load(context: Context): BookContent {
        val encoding = if (fields[6] == "UTF-8") Charsets.UTF_8 else charset("Windows-31J")
        val cached = File(context.cacheDir, "$key.html")
        val table by lazy { JSONObject(context.assets.open("gaiji.json").bufferedReader().use { it.readText() }) }
        fun parse(text: String) = parseBook(text, "https://www.aozora.gr.jp/$path") { name ->
            table.optString(name).ifEmpty { null }
        }
        val name = path.substringAfterLast('/')
        val bundled = context.assets.list("")?.contains(name) == true
        if (bundled) return parse(context.assets.open(name).bufferedReader(encoding).use { it.readText() })
        if (cached.exists()) {
            runCatching { parse(cached.readText(encoding)) }.getOrNull()?.let { return it }
        }
        val http = URL("https://www.aozora.gr.jp/$path").openConnection() as HttpURLConnection
        http.connectTimeout = 15000
        http.readTimeout = 25000
        val bytes = try {
            check(http.responseCode == 200)
            http.inputStream.use { it.readBytes() }
        } finally {
            http.disconnect()
        }
        val sections = parse(String(bytes, encoding))
        runCatching {
            val temp = File.createTempFile("book", ".tmp", context.cacheDir)
            try {
                temp.writeBytes(bytes)
                temp.renameTo(cached)
            } finally {
                temp.delete()
            }
        }
        return sections
    }
}

data class Heading(val level: Int, val title: String, val section: Int, val offset: Int, val opensBook: Boolean) {
    val position get() = PinePosition(section.toString(), offset)
}

class BookContent(
    val sections: List<String> = emptyList(),
    val headings: List<Heading> = emptyList(),
    val illustrations: Map<Int, List<Illustration>> = emptyMap(),
    // 以前の版は見出しにも p を使い、挿絵を代替テキストに置き換えていた。その原文との違いを記録する。
    private val edits: Map<Int, List<SourceEdit>> = emptyMap(),
) {
    fun restore(saved: PinePosition?): PinePosition? {
        val changes = edits[saved?.chapter?.toIntOrNull()] ?: return saved
        return saved?.copy(offset = changes.current(saved.offset))
    }

    fun bookmark(position: PinePosition): PinePosition {
        val changes = edits[position.chapter.toIntOrNull()] ?: return position
        return position.copy(offset = changes.old(position.offset))
    }
}

class UnsupportedBook : Exception()

/** base は本文 HTML の URL。省略すると挿絵も代替テキストにする。 */
fun parseBook(source: String, base: String? = null, gaiji: (String) -> String? = { null }): BookContent {
    // 外部 DTD を避け、本文と底本情報の段落だけを SDK に渡す。
    val start = source.indexOf("<body")
    val end = source.indexOf("</body>")
    if (start < 0 || end <= start) throw UnsupportedBook()
    val parser = Xml.newPullParser()
    parser.setInput(source.substring(start, end + 7).replace("&nbsp;", "&#160;").reader())
    var depth = 0
    var skipped = 0
    var hasMainText = false
    val line = StringBuilder()
    var part = SectionBuilder()
    val figures = mutableListOf<SectionBuilder.Figure>()
    var rubyDepth = 0
    var bytes = 0
    val sections = mutableListOf<String>()
    val headings = mutableListOf<Heading>()
    val illustrations = mutableMapOf<Int, List<Illustration>>()
    val edits = mutableMapOf<Int, List<SourceEdit>>()
    var headingLevel: Int? = null
    val markup = Regex("<rt>.*?</rt>|<[^>]+>")
    fun append(text: String) {
        line.append(IllustratedText.escape(text))
    }
    fun flushPart() {
        if (part.isEmpty) return
        if (part.edits.isNotEmpty()) edits[sections.size] = part.edits
        if (part.illustrations.isNotEmpty()) illustrations[sections.size] = part.illustrations
        sections.add(part.source)
        part = SectionBuilder()
        bytes = 0
    }
    fun flushLine() {
        val edges = charArrayOf(' ', '\t', '\r', '\n')
        val value = line.toString().trim(*edges)
        val leading = line.indexOfFirst { it !in edges }.coerceAtLeast(0)
        val level = headingLevel
        val images = if (level != null) emptyList() else figures.map { figure ->
            fun inside(at: Int) = (at - leading).coerceIn(0, value.length)
            figure.copy(range = inside(figure.range.first) until inside(figure.range.last + 1))
        }
        line.clear()
        figures.clear()
        if (value.isEmpty() && images.isEmpty()) return
        hasMainText = true
        if (value.isNotEmpty()) {
            val size = value.toByteArray().size
            // 長編の組版を段落の境目で分けて、画面の操作を長く止めないようにする。
            if (bytes + size > 12000) flushPart()
            // 見出しを段落として保存していた版と同じ区間で分割する。
            bytes += size + 7
        }
        if (level == null) {
            part.paragraph(value, images)
            return
        }
        val title = value.replace(markup, "").replace("&lt;", "<").replace("&gt;", ">")
            .replace("&amp;", "&").trim()
        val opensBook = sections.isEmpty() && part.isEmpty
        part.append("<h$level")
        part.replace(0, ">")
        if (title.isNotEmpty()) headings.add(Heading(level, title, sections.size, part.offset, opensBook))
        part.append("$value</h$level")
        part.replace(0, ">")
    }
    val blocks = setOf("div", "p", "h3", "h4", "h5", "tr")
    while (parser.next() != XmlPullParser.END_DOCUMENT) {
        val name = parser.name
        when (parser.eventType) {
            XmlPullParser.START_TAG -> {
                if (depth == 0) {
                    if (name != "div") continue
                    when (parser.getAttributeValue(null, "class")) {
                        "main_text" -> Unit
                        "bibliographical_information" -> if (!hasMainText) continue
                        else -> continue
                    }
                }
                depth++
                when {
                    skipped > 0 || name == "rp" || name == "script" || name == "style" -> skipped++
                    name == "br" || name in blocks -> {
                        flushLine()
                        if (name.startsWith("h")) headingLevel = name.drop(1).toInt()
                    }
                    name == "ruby" || name == "rt" -> {
                        if (name == "ruby") rubyDepth++
                        line.append("<$name>")
                    }
                    name == "img" -> {
                        val path = parser.getAttributeValue(null, "src").orEmpty()
                        val external = "/gaiji/" in path || parser.getAttributeValue(null, "class") == "gaiji"
                        val char = if (external) gaiji(path.substringAfterLast('/')) else null
                        val alt = parser.getAttributeValue(null, "alt")
                        val start = line.length
                        append(char ?: alt ?: "〓")
                        // ルビの中の画像は親文字や読みとして扱うため、代替テキストのまま残す。
                        val url = if (external || rubyDepth > 0) null else Illustration.resolve(path, base)
                        if (url != null) {
                            fun length(name: String) = parser.getAttributeValue(null, name)?.trim()?.removeSuffix("px")
                                ?.toFloatOrNull()?.takeIf { it in 1f..16384f }
                            val width = length("width")
                            val height = length("height")
                            val size = if (width != null && height != null) ImageSize(width, height) else null
                            figures.add(SectionBuilder.Figure(start until line.length, url, alt.orEmpty(), size))
                        }
                    }
                }
            }
            XmlPullParser.TEXT -> if (depth > 0 && skipped == 0) append(parser.text)
            XmlPullParser.END_TAG -> if (depth > 0) {
                depth--
                when {
                    skipped > 0 -> skipped--
                    name == "ruby" || name == "rt" -> {
                        if (name == "ruby") rubyDepth--
                        line.append("</$name>")
                    }
                    name in blocks -> {
                        flushLine()
                        if (name.startsWith("h")) headingLevel = null
                    }
                }
                if (depth == 0) flushPart()
            }
        }
    }
    if (!hasMainText || sections.isEmpty()) throw UnsupportedBook()
    return BookContent(sections, headings, illustrations, edits)
}
