package dev.pine

/**
 * 画面に出た文字を、原文の文字位置（Unicode スカラー数）に対応付ける。
 * 文字参照を含む本文やルビの親文字は、組版結果では全文字が同じ原文範囲を持つ。
 * 範囲の先頭から数えると参照やタグの分だけずれるため、原文を読み直して一文字ずつ照合する。
 */
internal class PineSourceMap(source: String, xhtml: Boolean) {
    private val input = source.codePoints().toArray()
    private val characters = IntArray(input.size)
    private val starts = IntArray(input.size)
    private val ends = IntArray(input.size)
    private var count = 0
    private var cursor = 0

    init {
        var i = 0
        var hidden: String? = null
        while (i < input.size) {
            val start = i
            if (xhtml && input[i] == '<'.code) {
                val end = tagEnd(i)
                val name = String(input, i + 1, maxOf(0, end - i - 2)).takeWhile { !it.isWhitespace() }
                i = end
                if (hidden != null) {
                    if (name == "/$hidden") hidden = null
                } else if (name in HIDDEN) hidden = name
                continue
            }
            var character = input[i++]
            if (xhtml && character == '&'.code) {
                val end = (i until minOf(input.size, i + 12)).firstOrNull { input[it] == ';'.code }
                val value = end?.let { decode(String(input, i, it - i)) }
                if (value != null) {
                    character = value
                    i = end + 1
                }
            }
            if (hidden != null) continue
            characters[count] = character
            starts[count] = start
            ends[count++] = i
        }
    }

    private fun matches(text: String, at: Int) =
        at + text.length <= input.size && text.indices.all { input[at + it] == text[it].code }

    // 閉じる > の次の位置。属性値の中では > をそのまま書ける。
    private fun tagEnd(start: Int): Int {
        var i = start + 1
        if (matches("!--", i)) {
            i += 3
            while (i < input.size && !matches("-->", i)) i++
            return minOf(input.size, i + 3)
        }
        var quote = 0
        while (i < input.size && (quote != 0 || input[i] != '>'.code)) {
            if (input[i] == quote) quote = 0
            else if (quote == 0 && (input[i] == '"'.code || input[i] == '\''.code)) quote = input[i]
            i++
        }
        return minOf(input.size, i + 1)
    }

    private fun decode(name: String): Int? = when {
        name.startsWith("#x") -> name.drop(2).toIntOrNull(16)
        name.startsWith("#") -> name.drop(1).toIntOrNull()
        else -> mapOf("amp" to '&', "lt" to '<', "gt" to '>', "quot" to '"', "apos" to '\'')[name]?.code
    }?.takeIf(Character::isValidCodePoint)

    /** 表示した順に呼ぶ。原文にない記号などは null を返し、続く文字の照合には影響させない。 */
    fun range(text: String, start: Int, end: Int): IntRange? {
        while (cursor < count && starts[cursor] < start) cursor++
        var found: IntRange? = null
        for (character in text.codePoints().toArray()) {
            var i = cursor
            while (i < count && starts[i] < end && characters[i] != character) i++
            if (i >= count || starts[i] >= end) continue
            found = (found?.first ?: starts[i]) until ends[i]
            cursor = i + 1
        }
        return found
    }

    private companion object {
        val HIDDEN = setOf("rt", "rp", "head", "script", "style", "template")
    }
}
