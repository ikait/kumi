package dev.pine.aozora

import android.util.AtomicFile
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.UUID

/**
 * しおりやマーカーの位置。区間の分け方や文字サイズに左右されないよう、ルビの読みを除いた作品全体の
 * 文字位置（Unicode スカラー数）で持つ。作品の更新に備え、対象の文字列と前後の文も一緒に保存する。
 * 挿絵に付けたしおりでは、images に、対象の直前の挿絵から数えて何枚前かを入れる。負の値は作品の末尾で、対象の後の何枚目か。
 */
data class TextAnchor(val revision: String, val start: Int, val end: Int, val total: Int,
                      val quote: String, val before: String, val after: String, val images: Int = 0)

/** しおり、またはマーカーとメモ。 */
data class Annotation(val kind: Kind, val anchor: TextAnchor, val note: String = "",
                      val id: String = UUID.randomUUID().toString(),
                      val created: Long = System.currentTimeMillis() / 1000) {
    enum class Kind(val key: String) { BOOKMARK("bookmark"), MARKER("marker") }

    /** 一覧に表示する対象の文字列。改行は一つの空白にする。 */
    fun quote(limit: Int) = anchor.quote.take(limit).split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")

    fun toJson(): JSONObject = JSONObject().put("id", id).put("kind", kind.key).put("note", note).put("created", created)
        .put("anchor", JSONObject().put("revision", anchor.revision).put("start", anchor.start).put("end", anchor.end)
            .put("total", anchor.total).put("quote", anchor.quote).put("before", anchor.before).put("after", anchor.after)
            .apply { if (anchor.images != 0) put("images", anchor.images) })

    companion object {
        fun fromJson(json: JSONObject): Annotation {
            val anchor = json.getJSONObject("anchor")
            val kind = json.getString("kind")
            return Annotation(Kind.entries.firstOrNull { it.key == kind } ?: throw JSONException("kind"),
                TextAnchor(anchor.getString("revision"), anchor.getInt("start"), anchor.getInt("end"), anchor.getInt("total"),
                    anchor.getString("quote"), anchor.getString("before"), anchor.getString("after"),
                    if (anchor.isNull("images")) 0 else anchor.getInt("images")),
                json.getString("note"), json.getString("id"), json.getLong("created"))
        }
    }
}

/**
 * 一作品のしおりとメモを端末内のファイルに保存する。iOS 版と同じ形式を使う。
 * 作品の版が変わっても引き継ぐため、ファイル名には作品の番号だけを使う。
 */
class AnnotationStore(private val folder: File, private val book: String) {
    private val file = AtomicFile(File(folder, "$book.json"))
    var items = emptyList<Annotation>()
        private set
    /** 読めないデータがあった。元のファイルは別名で残してある。 */
    var damaged = false
        private set
    // 元のデータを退避できないときは、上書きで失わないように保存を止める。
    private var writable = true

    init {
        try {
            // 書き込みの途中で終了していれば、AtomicFile が直前の内容に戻す。
            val bytes = if (File(folder, "$book.json").exists() || File(folder, "$book.json.bak").exists()) file.readFully() else null
            if (bytes != null) read(bytes)
        } catch (error: IOException) {
            damaged = true
            writable = false
        }
    }

    private fun read(bytes: ByteArray) {
        val values = try {
            val saved = JSONObject(String(bytes))
            if (saved.getInt("version") != 1) throw JSONException("version")
            val list = saved.getJSONArray("items")
            // 一件が壊れていても、ほかのメモは読み込む。
            (0 until list.length()).map { runCatching { Annotation.fromJson(list.getJSONObject(it)) }.getOrNull() }
        } catch (error: JSONException) {
            listOf(null)
        }
        items = values.filterNotNull()
        if (items.size == values.size) return
        damaged = true
        File(folder, "$book.damaged-${System.currentTimeMillis()}.json").outputStream().use {
            it.write(bytes)
            it.fd.sync()
        }
        write(items)
    }

    /** 同じ id があれば置き換える。保存できなかったときは IOException を投げ、画面に出す内容も変えない。 */
    fun save(item: Annotation) {
        val next = if (items.any { it.id == item.id }) items.map { if (it.id == item.id) item else it } else items + item
        write(next)
        items = next
    }

    fun delete(ids: Set<String>) {
        val next = items.filter { it.id !in ids }
        write(next)
        items = next
    }

    private fun write(items: List<Annotation>) {
        if (!writable) throw IOException("元のデータを読み込めていません")
        if (!folder.isDirectory && !folder.mkdirs()) throw IOException("保存先を作れません")
        val json = JSONObject().put("version", 1).put("items", JSONArray(items.map { it.toJson() }))
        val stream = file.startWrite()
        try {
            stream.write(json.toString().toByteArray())
            // finishWrite はディスクへの反映に失敗しても例外を投げないので、先に確かめる。
            stream.fd.sync()
        } catch (error: IOException) {
            file.failWrite(stream)
            throw error
        }
        file.finishWrite(stream)
    }
}
