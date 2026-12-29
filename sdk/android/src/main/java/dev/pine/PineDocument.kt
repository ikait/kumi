package dev.pine

import android.content.SharedPreferences
import dev.pine.sample.PineNativeTextView
import org.json.JSONException
import org.json.JSONObject

/** 同じ文書の同じ版に対する原文の文字位置。 */
data class PinePosition(val chapter: String, val offset: Int = 0) {
    init {
        require(chapter.isNotEmpty() && offset >= 0)
    }

    fun save(preferences: SharedPreferences, key: String) {
        val data = JSONObject().put("chapter", chapter).put("offset", offset)
        preferences.edit().putString(key, data.toString()).apply()
    }

    companion object {
        fun load(preferences: SharedPreferences, key: String): PinePosition? {
            val raw = preferences.all[key] as? String ?: return null
            return try {
                val data = JSONObject(raw)
                val id = data.getString("chapter")
                val offset = data.getInt("offset")
                if (id.isEmpty() || offset < 0) null else PinePosition(id, offset)
            } catch (_: JSONException) {
                null
            }
        }
    }
}

class PineDocument(
    chapters: List<String>,
    val format: Format = Format.XHTML,
    private val load: (String) -> String,
) {
    enum class Format { TEXT, MARKDOWN, XHTML }
    val chapters = chapters.toList()
    /** 画像番号は章ごとに 0 から始まるので、章を替えるたびに対応を作り直す。 */
    internal var images: ((String) -> PineNativeTextView.ImageProvider)? = null
    /** 読めない章の代わりに [PineBook] が使う本文。null なら、一章の失敗を本全体の失敗にする。 */
    internal var placeholder: String? = null
    init {
        require(chapters.isNotEmpty() && chapters.none { it.isEmpty() } && chapters.distinct().size == chapters.size)
    }

    fun sourceFor(chapter: String): String {
        require(chapter in chapters)
        return load(chapter)
    }
}
