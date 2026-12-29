package dev.pine.aozora

import java.text.Normalizer
import kotlin.math.abs

/** 変換後の本文の一部分。区間の番号と、その区間の原文での文字位置（Unicode スカラー数）で表す。end は含まない。 */
data class BookRange(val section: Int, val start: Int, val end: Int)

/** 画面の先頭から始まる対象。images は [TextAnchor.images] と同じ。 */
data class Lead(val range: IntRange, val images: Int)

/** first と last は、抜粋を作るときに使う、ルビの読みを除いた本文での位置。last は含まない。 */
data class SearchMatch(val range: BookRange, val first: Int, val last: Int)

/** matched は text の中の UTF-16 の範囲。 */
data class Excerpt(val text: String, val matched: IntRange)

/** 作品全体の検索用データ。未表示の区間も組版せずに検索できるよう、変換後の本文だけから作る。 */
class SearchIndex(sources: List<String>) {
    private val sections = sources.map {
        checkInterrupted()
        SearchText(it)
    }
    private val starts = sections.runningFold(0) { sum, text -> sum + text.size }

    /** 呼び出したスレッドが中断されたら、途中で InterruptedException を投げて終わる。 */
    fun find(query: String): List<SearchMatch> {
        val needle = SearchText.needle(query)
        if (needle.isEmpty()) return emptyList()
        return sections.flatMapIndexed { index, text ->
            checkInterrupted()
            text.find(needle, index)
        }
    }

    /** 一致した箇所の前後を同じ段落から抜き出す。 */
    fun excerpt(match: SearchMatch) = sections[match.range.section].excerpt(match)

    /** 作品の先頭からの割合。 */
    fun progress(match: SearchMatch): Float {
        val section = match.range.section
        return (starts[section] + sections[section].characterAt(match.first)).toFloat() / maxOf(1, starts.last())
    }

    /** ルビの読みを除いた文字数。 */
    val count get() = starts.last()

    /** 原文の位置にある文字。位置が文字の間なら次の文字。 */
    fun character(section: Int, offset: Int) = starts[section] + sections[section].characterFrom(offset)

    fun sectionEnd(section: Int) = starts[section + 1]

    /** 区間ごとの原文の範囲を、作品全体の文字の範囲にまとめる。 */
    fun characters(parts: List<BookRange>): IntRange? {
        val first = parts.firstOrNull() ?: return null
        val last = parts.last()
        val start = character(first.section, first.start)
        val end = starts[last.section] + sections[last.section].characterEnd(last.end)
        return (start until end).takeIf { !it.isEmpty() }
    }

    /** 作品全体の文字の範囲を、表示に使う区間ごとの原文の範囲に分ける。 */
    fun ranges(characters: IntRange): List<BookRange> = sections.indices.mapNotNull { index ->
        val from = maxOf(characters.first, starts[index]) - starts[index]
        val until = minOf(characters.last + 1, starts[index + 1]) - starts[index]
        if (from < until) sections[index].source(from, until, index) else null
    }

    /** 画面の先頭から始まる対象。挿絵には文字の位置がないので、近くの本文の範囲と、そこから数えた挿絵の順番で表す。 */
    fun lead(section: Int, offset: Int): Lead? {
        if (count == 0) return null
        val image = sections[section].imageFrom(offset)
        if (image == null) {
            if (sections[section].size == 0) return null
            val start = character(section, offset)
            return Lead(start until minOf(count, start + LEAD), 0)
        }
        val start = starts[section] + image.character
        val group = images(start)
        val index = group.indexOf(BookRange(section, image.start, image.end))
        return if (start < count) Lead(start until minOf(count, start + LEAD), group.size - index)
            else Lead(maxOf(0, count - LEAD) until count, -index - 1)
    }

    // 作品全体の文字の間にある挿絵。
    private fun images(character: Int) = sections.flatMapIndexed { index, text ->
        text.images.filter { starts[index] + it.character == character }.map { BookRange(index, it.start, it.end) }
    }

    /** 表示に使う範囲。挿絵を指していて、その挿絵が今の本文になければ、近くの本文にする。 */
    fun parts(characters: IntRange, images: Int): List<BookRange> {
        val group = if (images == 0) emptyList() else images(if (images > 0) characters.first else characters.last + 1)
        val image = group.getOrNull(if (images > 0) group.size - images else -images - 1)
        return if (image != null) listOf(image) else ranges(characters)
    }

    private val all by lazy(LazyThreadSafetyMode.PUBLICATION) {
        IntArray(count).also { sections.forEachIndexed { index, text -> text.copyTo(it, starts[index]) } }
    }

    fun text(from: Int, until: Int): String = String(all, from, until - from)

    fun anchor(range: IntRange, revision: String, images: Int = 0) = TextAnchor(revision, range.first, range.last + 1, count,
        text(range.first, range.last + 1), text(maxOf(0, range.first - CONTEXT), range.first),
        text(range.last + 1, minOf(count, range.last + 1 + CONTEXT)), images)

    /** 保存した位置に同じ文字列がなければ、前後の文も使って探し直す。 */
    fun locate(anchor: TextAnchor, revision: String): IntRange? {
        val quote = anchor.quote.codePoints().toArray()
        if (quote.isEmpty()) return null
        // アプリの更新で本文の取り込み方が変わると、同じ版でも文字数がずれる。短い語が元の位置で偶然一致しても使わない。
        if (anchor.revision == revision && anchor.total == count && anchor.start >= 0 && anchor.end <= count &&
            anchor.end - anchor.start == quote.size && matches(quote, anchor.start)) return anchor.start until anchor.end
        val before = anchor.before.codePoints().toArray()
        val after = anchor.after.codePoints().toArray()
        // 前後の文が長く一致する箇所を選び、同じなら元の位置に近い方にする。
        var best = -1
        var bestScore = -1
        for (start in places(quote, 0, count)) {
            var score = 0
            while (score < before.size && start - score > 0 && all[start - score - 1] == before[before.size - score - 1]) score++
            var i = 0
            while (i < after.size && start + quote.size + i < count && all[start + quote.size + i] == after[i]) i++
            score += i
            if (score < bestScore || (score == bestScore &&
                    abs(best - anchor.start) <= abs(start - anchor.start))) continue
            best = start
            bestScore = score
        }
        if (best >= 0 && quote.size + bestScore >= minOf(EVIDENCE, quote.size + before.size + after.size))
            return best until best + quote.size
        // 対象の文字列そのものが直されていても、前後の文が残っていればその間を対象にする。
        if (before.size < EVIDENCE || after.size < EVIDENCE) return null
        return places(before, 0, count).mapNotNull { place ->
            val start = place + before.size
            val limit = minOf(count.toLong(), start + quote.size * 2L + 16 + after.size).toInt()
            places(after, start, limit).firstOrNull()?.takeIf { it > start }?.let { start until it }
        }.minByOrNull { abs(it.first - anchor.start) }
    }

    private fun matches(needle: IntArray, at: Int) = needle.indices.all { all[at + it] == needle[it] }

    private fun places(needle: IntArray, from: Int, until: Int) =
        (from..until - needle.size).filter { matches(needle, it) }

    private companion object {
        const val CONTEXT = 32
        // 一致とみなすのに必要な文字数。短い語だけが別の場所で偶然一致するのを防ぐ。
        const val EVIDENCE = 8
        // しおりと検索前の位置に使う文字数。
        const val LEAD = 40
    }

    private fun checkInterrupted() {
        if (Thread.currentThread().isInterrupted) throw InterruptedException()
    }
}

/** 一区間の本文。表記の違いをまとめた文字列と、元の文字・原文位置を対応付ける。 */
private class SearchText(source: String) {
    private val characters: IntArray
    private val from: IntArray
    private val until: IntArray
    private val folded: IntArray
    // folded の各要素が属する文字のまとまりと、そのまとまりの先頭の文字。
    private val owners: IntArray
    private val clusters: IntArray
    private val breaks = HashSet<Int>()
    class Image(val character: Int, val start: Int, val end: Int)
    /** 挿絵の原文位置と、その次の文字。 */
    val images = ArrayList<Image>()
    val size get() = characters.size

    init {
        val input = source.codePoints().toArray()
        val characters = Ints(input.size)
        val from = Ints(input.size)
        val until = Ints(input.size)
        var i = 0
        var reading = false
        while (i < input.size) {
            val start = i
            if (input[i] == '<'.code) {
                while (i < input.size && input[i] != '>'.code) i++
                i = minOf(input.size, i + 1)
                val tag = String(input, start, i - start)
                if (tag == "<rt>") reading = true
                else if (tag == "</rt>") reading = false
                else if (tag.startsWith("<img")) images.add(Image(characters.size, start, i))
                else if (tag == "</p>" || (tag.startsWith("</h") && tag != "</html>")) {
                    breaks.add(characters.size)
                    characters.add('\n'.code)
                    from.add(start)
                    until.add(start)
                }
                continue
            }
            var character = input[i++]
            // 取り込み時に、本文の記号はこの三つの文字参照だけに揃えている。
            if (character == '&'.code) {
                val name = String(input, i, minOf(4, input.size - i))
                val entity = ENTITIES.firstOrNull { name.startsWith(it.first) }
                if (entity != null) {
                    character = entity.second.code
                    i += entity.first.length
                }
            }
            if (reading) continue
            characters.add(character)
            from.add(start)
            until.add(i)
        }
        this.characters = characters.toArray()
        this.from = from.toArray()
        this.until = until.toArray()
        val folded = Ints(characters.size)
        val owners = Ints(characters.size)
        val clusters = Ints(characters.size)
        val known = HashMap<String, IntArray>()
        i = 0
        while (i < this.characters.size) {
            val next = clusterEnd(this.characters, i)
            val units = if (i in breaks) intArrayOf(PARAGRAPH) else fold(this.characters, i, next, known)
            for (unit in units) {
                folded.add(unit)
                owners.add(clusters.size)
            }
            clusters.add(i)
            i = next
        }
        clusters.add(this.characters.size)
        this.folded = folded.toArray()
        this.owners = owners.toArray()
        this.clusters = clusters.toArray()
    }

    fun characterAt(cluster: Int) = clusters[cluster]

    fun copyTo(target: IntArray, at: Int) { characters.copyInto(target, at) }

    // 原文の位置は文字の順に並んでいる。
    private inline fun search(passed: (Int) -> Boolean): Int {
        var low = 0
        var high = characters.size
        while (low < high) {
            val middle = (low + high) / 2
            if (passed(middle)) low = middle + 1 else high = middle
        }
        return low
    }

    fun characterFrom(offset: Int) = search { until[it] <= offset }.coerceAtMost(maxOf(0, characters.size - 1))

    /** 原文の位置から見て、次の文字より先にある挿絵。 */
    fun imageFrom(offset: Int): Image? {
        val next = search { until[it] <= offset }
        return images.firstOrNull { it.end > offset && (next == characters.size || it.start < from[next]) }
    }

    fun characterEnd(offset: Int) = search { from[it] < offset }

    // 段落の境目には表示する文字がないので、両端から除く。
    fun source(first: Int, last: Int, section: Int): BookRange? {
        val start = (first until last).firstOrNull { it !in breaks } ?: return null
        val end = (last - 1 downTo first).first { it !in breaks }
        return BookRange(section, from[start], until[end])
    }

    fun find(needle: IntArray, section: Int): List<SearchMatch> {
        val result = ArrayList<SearchMatch>()
        var i = 0
        while (i + needle.size <= folded.size) {
            val end = i + needle.size
            // 一文字が複数の文字に展開される「㍻」などは、全体が一致したときだけ対象にする。
            if (folded[i] == needle[0] && (i == 0 || owners[i - 1] != owners[i]) &&
                (end == folded.size || owners[end] != owners[end - 1]) &&
                needle.indices.all { folded[i + it] == needle[it] }) {
                val first = owners[i]
                val last = owners[end - 1] + 1
                val range = BookRange(section, from[clusters[first]], until[clusters[last] - 1])
                result.add(SearchMatch(range, first, last))
                i = end
            } else i++
        }
        return result
    }

    fun excerpt(match: SearchMatch): Excerpt {
        val count = clusters.size - 1
        var first = match.first
        while (first > 0 && match.first - first < 14 && clusters[first - 1] !in breaks) first--
        var last = match.last
        while (last < count && last - match.last < 48 && clusters[last] !in breaks) last++
        // 本文に残る改行や字下げは、一覧では一つの空白として見せる。
        fun text(from: Int, to: Int) = buildString {
            for (i in clusters[from] until clusters[to]) {
                appendCodePoint(if (isSpace(characters[i])) ' '.code else characters[i])
            }
        }
        val opening = first > 0 && clusters[first - 1] !in breaks
        val closing = last < count && clusters[last] !in breaks
        val leading = text(first, match.first)
        val before = if (opening) "…$leading" else leading.trimStart(' ')
        val matched = text(match.first, match.last)
        val after = text(match.last, last) + if (closing) "…" else ""
        return Excerpt(before + matched + after, before.length until before.length + matched.length)
    }

    private class Ints(capacity: Int) {
        private var values = IntArray(maxOf(16, capacity))
        var size = 0
            private set
        fun add(value: Int) {
            if (size == values.size) values = values.copyOf(size * 2)
            values[size++] = value
        }
        fun toArray(): IntArray = values.copyOf(size)
    }

    companion object {
        // 段落の境目。検索語には現れない値にして、段落をまたいだ一致を防ぐ。
        private const val PARAGRAPH = -1
        private val ENTITIES = listOf("amp;" to '&', "lt;" to '<', "gt;" to '>')
        // 単独の濁点・半濁点と半角の濁点・半濁点。結合用の文字に置き換える。
        private val VOICED = mapOf(0x309b to 0x3099, 0xff9e to 0x3099, 0x309c to 0x309a, 0xff9f to 0x309a)
        // 同じ Shift_JIS の記号が、OS の変換表によって別の文字になるものを揃える。
        private val SYMBOLS = mapOf(0x301c to 0x7e, 0x2015 to 0x2014, 0x2225 to 0x2016, 0x2212 to 0x2d)

        fun needle(query: String): IntArray {
            val input = query.trim { isSpace(it.code) }.codePoints().toArray()
            val known = HashMap<String, IntArray>()
            val result = Ints(input.size)
            var i = 0
            while (i < input.size) {
                val next = clusterEnd(input, i)
                fold(input, i, next, known).forEach(result::add)
                i = next
            }
            return result.toArray()
        }

        private fun isSpace(character: Int) = Character.isWhitespace(character) || Character.isSpaceChar(character)

        // 濁点や異体字の指定を親の文字から離さない。離すと「か」で「が」の一部だけが見つかる。
        private fun clusterEnd(text: IntArray, start: Int): Int {
            var end = start + 1
            while (end < text.size && isMark(text[end])) end++
            return end
        }

        private fun isMark(character: Int): Boolean {
            if (character < 0x300) return false
            if (character in VOICED) return true
            return when (Character.getType(character).toByte()) {
                Character.NON_SPACING_MARK, Character.COMBINING_SPACING_MARK, Character.ENCLOSING_MARK -> true
                else -> false
            }
        }

        /** 全角と半角、大文字と小文字、ひらがなとカタカナ、合成済みの文字と結合文字を区別しない。 */
        private fun fold(text: IntArray, start: Int, end: Int, known: HashMap<String, IntArray>): IntArray {
            if (end - start == 1) {
                val value = text[start]
                if (value in 0x3041..0x3096 || value in 0x4e00..0x9fff) return intArrayOf(value)
                if (value in 0x30a1..0x30f4) return intArrayOf(value - 96)
            }
            return known.getOrPut(String(text, start, end - start)) {
                val plain = buildString {
                    for (i in start until end) {
                        if (text[i] in 0xfe00..0xfe0f || text[i] in 0xe0100..0xe01ef) continue
                        appendCodePoint(VOICED[text[i]] ?: text[i])
                    }
                }
                val kana = buildString {
                    for (char in Normalizer.normalize(plain, Normalizer.Form.NFKD).lowercase()) {
                        append(if (char in 'ァ'..'ヶ' || char == 'ヽ' || char == 'ヾ') char - 96 else char)
                    }
                }
                Normalizer.normalize(kana, Normalizer.Form.NFC).codePoints()
                    .map { if (isSpace(it)) ' '.code else SYMBOLS[it] ?: it }.toArray()
            }
        }
    }
}
