package dev.pine

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.LruCache
import dev.pine.sample.PineNativeRendererSample
import dev.pine.sample.PineNativeTextView
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.write

/** EPUB を開けなかった理由。[code] は C ABI のエラー番号。 */
class PineEpubException(val reason: Reason, val code: Int) : IOException("EPUB: $reason ($code)") {
    enum class Reason {
        /** ファイルを読めない。 */
        UNREADABLE,
        /** ZIP や XML が壊れている、または本の外を指すなど安全に扱えない。 */
        INVALID,
        /** EPUB 2、固定レイアウトなど、対象外の形式。 */
        UNSUPPORTED,
        /** DRM などで暗号化されている。 */
        ENCRYPTED,
        /** ファイル数や展開後の大きさが上限を超える。 */
        TOO_LARGE,
        /** 指定した章やファイルが本の中にない。 */
        NOT_FOUND,
        OTHER,
    }

    internal constructor(code: Int) : this(Reason.entries.getOrNull(code - 7) ?: Reason.OTHER, code)
}

/**
 * 暗号化されていない EPUB 3。
 *
 * 書誌、章の順序、目次は開いたときに読み、章と画像は必要になったときだけ展開する。通信や、ディスクへの展開はしない。
 * 複数のスレッドから使える。使い終えたら [close] を呼ぶ。以後の読み込みは IllegalStateException になる。
 */
class PineEpub private constructor(input: ByteArray, isPath: Boolean) : AutoCloseable {
    data class Metadata(
        val title: String?,
        val creators: List<String>,
        val language: String?,
        val publisher: String?,
        /** 本の識別子。[modified] と組にすると版を区別できる。 */
        val identifier: String?,
        val modified: String?,
    )

    data class Chapter(
        /** 本の中の位置。[PinePosition] と [PineDocument] の章 ID に使う。 */
        val path: String,
        /** 注などの補足は false。 */
        val linear: Boolean,
    )

    data class TocEntry(
        val title: String,
        /** 最上位を 0 とする深さ。 */
        val level: Int,
        /** 見出しだけの項目では null。 */
        val chapter: String?,
        val fragment: String?,
    )

    enum class PageProgression { DEFAULT, LTR, RTL }

    /** 章を読んだときに得た画像と目印。本文は大きいので残さない。 */
    private class References(val images: List<String?>, val anchors: Map<String, Int>)

    // 読み込みは同時に進め、解放だけは全員が終わるのを待つ。
    private val lock = ReentrantReadWriteLock()
    private var handle = 0L
    private val references = ConcurrentHashMap<String, References>()
    // 展開した画素の合計。本を読み進めても増え続けないようにする。
    private val pictures = object : LruCache<String, Bitmap>(
        (Runtime.getRuntime().maxMemory() / 8).coerceAtMost(64L shl 20).toInt()
    ) {
        override fun sizeOf(key: String, value: Bitmap) = value.byteCount
    }

    val metadata: Metadata
    /** 読み順。 */
    val chapters: List<Chapter>
    /** 入れ子を深さ付きの一列に並べた目次。目次のない本では空。 */
    val toc: List<TocEntry>
    val pageProgression: PageProgression
    /** 表紙の画像の位置。[image] に渡す。 */
    val cover: String?

    /** ファイルを開いたままにし、必要な部分だけを読む。開いている間は書き換えない。 */
    constructor(file: File) : this(file.path.toByteArray(), true)
    /** content:// の URI など、ファイルの経路がないときに使う。 */
    constructor(data: ByteArray) : this(data, false)

    init {
        val status = IntArray(1)
        handle = PineEpubFile.open(input, isPath, status)
        if (status[0] != 0) throw PineEpubException(status[0])
        try {
            val json = JSONObject(String(read(PACKAGE, "")))
            val info = json.getJSONObject("metadata")
            metadata = Metadata(info.text("title"), info.getJSONArray("creators").let { list ->
                List(list.length()) { list.getString(it) }
            }, info.text("language"), info.text("publisher"), info.text("identifier"), info.text("modified"))
            chapters = json.getJSONArray("spine").let { list ->
                List(list.length()) { list.getJSONObject(it).run { Chapter(getString("path"), getBoolean("linear")) } }
            }
            toc = json.getJSONArray("toc").let { list ->
                List(list.length()) {
                    list.getJSONObject(it).run {
                        TocEntry(getString("title"), getInt("level"), text("chapter"), text("fragment"))
                    }
                }
            }
            pageProgression = PageProgression.valueOf(json.getString("page_progression").uppercase(java.util.Locale.ROOT))
            cover = json.text("cover")
        } catch (error: Throwable) {
            close()
            throw error
        }
    }

    /**
     * [PineTextView] と [PineBook] に渡す文書。画像も本の中から表示する。
     * [PineBook] は、表示できない章があっても残りの章を開く。
     */
    val document: PineDocument by lazy {
        PineDocument(chapters.map { it.path }) { load(it).first }.also { document ->
            // 縦書きの本の先頭が置き換わっても、isRightBound が変わらないように向きを合わせる。
            val mode = if (pageProgression == PageProgression.RTL) "vertical-rl" else "horizontal-tb"
            document.placeholder =
                "<html><body style=\"writing-mode: $mode\"><p>この章を表示できません。</p></body></html>"
            document.images = { chapter ->
                val paths = referencesIn(chapter).images
                PineNativeTextView.ImageProvider { id -> paths.getOrNull(id)?.let(::picture) }
            }
        }
    }

    /** 目次の項目の移動先。見出しだけの項目では null。 */
    fun positionOf(entry: TocEntry): PinePosition? = entry.chapter?.let { position(it, entry.fragment) }

    /** 本文のリンクの移動先。本の外を指すリンクでは null。 */
    fun positionOfLink(target: String): PinePosition? {
        val chapter = Uri.decode(target.substringBefore('#'))
        if (chapters.none { it.path == chapter }) return null
        return position(chapter, target.substringAfter('#', "").takeIf { it.isNotEmpty() }?.let(Uri::decode))
    }

    // 目印が見つからなければ、ブラウザーと同じく章の先頭へ移る。読めない章の理由は、表示するときに分かる。
    private fun position(chapter: String, fragment: String?): PinePosition {
        val anchors = try {
            fragment?.let { referencesIn(chapter).anchors }
        } catch (_: PineEpubException) {
            null
        }
        return PinePosition(chapter, anchors?.get(fragment) ?: 0)
    }

    /** 本の中のファイルを、そのままの形式で読む。 */
    fun data(path: String): ByteArray = read(RESOURCE, path)

    /** 長辺を [maxPixelSize] 以下に縮小した画像。SVG など、OS が読めない形式では null。 */
    @JvmOverloads
    fun image(path: String, maxPixelSize: Int = 2048): Bitmap? {
        require(maxPixelSize > 0)
        val key = "$maxPixelSize/$path"
        pictures.get(key)?.let { return it }
        val data = data(path)
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, options)
        // 元の寸法で展開せずに縮小し、巨大な画像でメモリーを使い切るのを防ぐ。
        val longest = maxOf(options.outWidth, options.outHeight)
        options.inSampleSize = 1
        while (longest / options.inSampleSize > maxPixelSize) options.inSampleSize *= 2
        options.inJustDecodeBounds = false
        return BitmapFactory.decodeByteArray(data, 0, data.size, options)?.also { pictures.put(key, it) }
    }

    /** 描画の途中で壊れた画像や、閉じた後の再描画に当たっても、代わりの矩形を表示して続ける。 */
    private fun picture(path: String): Bitmap? = try {
        image(path)
    } catch (_: IOException) {
        null
    } catch (_: IllegalStateException) {
        null
    }

    private fun load(chapter: String): Pair<String, References> {
        val json = JSONObject(String(read(CHAPTER, chapter)))
        val images = json.getJSONArray("images")
        val anchors = json.getJSONObject("anchors")
        val found = References(
            List(images.length()) { if (images.isNull(it)) null else images.getString(it) },
            anchors.keys().asSequence().associateWith { anchors.getInt(it) },
        )
        references[chapter] = found
        return json.getString("xhtml") to found
    }

    private fun referencesIn(chapter: String) = references[chapter] ?: load(chapter).second

    private fun read(kind: Int, path: String): ByteArray = lock.read {
        check(handle != 0L) { "PineEpub is closed" }
        val status = IntArray(1)
        PineEpubFile.read(handle, kind, path.toByteArray(), status) ?: throw PineEpubException(status[0])
    }

    /** 繰り返し呼んでもよい。読み込み中なら終わるのを待つ。 */
    override fun close() = lock.write {
        if (handle != 0L) PineEpubFile.free(handle)
        handle = 0L
    }

    /** 閉じ忘れた本の領域も回収する。 */
    protected fun finalize() = close()

    private companion object {
        const val PACKAGE = 0
        const val CHAPTER = 1
        const val RESOURCE = 2

        fun JSONObject.text(name: String): String? = if (isNull(name)) null else getString(name)
    }
}

/** C ABI の本。渡すポインターの有効性は [PineEpub] が守る。 */
internal object PineEpubFile {
    init {
        PineNativeRendererSample().validateAbiVersion()
    }

    external fun open(input: ByteArray, isPath: Boolean, status: IntArray): Long
    external fun free(epub: Long)
    external fun read(epub: Long, kind: Int, path: ByteArray, status: IntArray): ByteArray?
}
