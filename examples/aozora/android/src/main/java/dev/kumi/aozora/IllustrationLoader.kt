package dev.kumi.aozora

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.os.Handler
import android.os.Looper
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import android.text.style.AbsoluteSizeSpan
import android.text.style.ForegroundColorSpan
import android.util.LruCache
import dev.kumi.sample.KumiNativeTextView
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

/** サーバーには届いたが、使える画像が得られなかった。 */
class InvalidIllustration(message: String) : IOException(message)

/** 挿絵の取得と、端末のキャッシュ。作品の更新日を含む名前で分け、差し替えられた画像を古いまま使い続けない。 */
class IllustrationFiles(
    cacheDir: File,
    key: String,
    private val open: (String) -> HttpURLConnection = { URL(it).openConnection() as HttpURLConnection },
) {
    val directory = File(File(cacheDir, "illustrations"), key)

    fun file(url: String): File {
        // cards/000123/files/fig.png の番号も含める。別の作品の画像を参照していても名前が重ならない。
        val parts = url.split('/').takeLast(3)
        return File(directory, "${parts.first()}-${parts.last()}")
    }

    /** 保存済みの画像の大きさ。壊れていれば消して取得し直せるようにする。 */
    fun cachedSize(url: String): ImageSize? {
        val file = file(url)
        if (!file.exists()) return null
        return size { BitmapFactory.decodeFile(file.path, it) } ?: null.also { file.delete() }
    }

    /** 展開せずに形式と画素数を確かめる。 */
    private fun size(decode: (BitmapFactory.Options) -> Unit): ImageSize? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        decode(options)
        val width = options.outWidth
        val height = options.outHeight
        if (options.outMimeType !in listOf("image/png", "image/jpeg", "image/gif")) return null
        if (width <= 0 || height <= 0 || width.toLong() * height > MAX_PIXELS) return null
        return ImageSize(width.toFloat(), height.toFloat())
    }

    fun fetch(url: String): ImageSize {
        val bytes = download(url)
        val size = size { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, it) } ?: throw InvalidIllustration("format")
        if (!directory.isDirectory && !directory.mkdirs() && !directory.isDirectory) throw InvalidIllustration("cache")
        val temp = File.createTempFile("image", ".tmp", directory)
        try {
            temp.writeBytes(bytes)
            if (!temp.renameTo(file(url))) throw InvalidIllustration("cache")
        } finally {
            temp.delete()
        }
        return size
    }

    private fun download(url: String): ByteArray {
        var target = url
        repeat(4) {
            if (!Illustration.allows(target)) throw InvalidIllustration("address")
            val http = open(target)
            try {
                // 自動で追うと、別のサイトへ移ったあとでしか確かめられない。
                http.instanceFollowRedirects = false
                http.connectTimeout = 15000
                http.readTimeout = 20000
                val code = http.responseCode
                if (code in listOf(301, 302, 303, 307, 308)) {
                    val location = http.getHeaderField("Location") ?: throw InvalidIllustration("redirect")
                    target = Illustration.resolve(location, target) ?: throw InvalidIllustration("redirect")
                    return@repeat
                }
                if (code != 200 || http.contentLength > MAX_BYTES) throw InvalidIllustration("response")
                val output = ByteArrayOutputStream()
                val buffer = ByteArray(16384)
                http.inputStream.use { input ->
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        // 大きさの申告がない、または実際と違う応答でも、上限を超えて読み込まない。
                        if (output.size() + count > MAX_BYTES) throw InvalidIllustration("size")
                        output.write(buffer, 0, count)
                        if (Thread.currentThread().isInterrupted) throw IOException("cancelled")
                    }
                }
                return output.toByteArray()
            } finally {
                http.disconnect()
            }
        }
        throw InvalidIllustration("redirect")
    }

    /** 必要な大きさを下回らない範囲で、縮めながら展開する。 */
    fun bitmap(url: String, width: Float, height: Float): Bitmap? {
        val size = cachedSize(url) ?: return null
        val options = BitmapFactory.Options()
        options.inSampleSize = 1
        while (size.width / (options.inSampleSize * 2) >= width && size.height / (options.inSampleSize * 2) >= height)
            options.inSampleSize *= 2
        // 細長い画像は片方の辺が基準に届かず、縮まないことがある。展開後の画素数にも上限を置く。
        while (size.width * size.height / options.inSampleSize / options.inSampleSize > MAX_DECODED) options.inSampleSize *= 2
        return BitmapFactory.decodeFile(file(url).path, options)
    }

    companion object {
        const val MAX_BYTES = 8 shl 20
        const val MAX_PIXELS = 32_000_000L
        private const val MAX_DECODED = 8_000_000f
    }
}

/** 一作品の挿絵の取得状況。本文の表示とは別に進め、組版に関わる変化は最後にまとめて知らせる。状態は画面のスレッドで扱う。 */
class IllustrationStore(content: BookContent, val files: IllustrationFiles) {
    enum class State { WAITING, READY, FAILED }

    private val uses = content.illustrations.toSortedMap().flatMap { (section, items) -> items.map { section to it } }
    private val states = mutableMapOf<String, State>()
    private val main = Handler(Looper.getMainLooper())
    private val network: ExecutorService = Executors.newFixedThreadPool(3)
    private val decoder: ExecutorService = Executors.newSingleThreadExecutor()
    private var remaining = 0
    private var closed = false
    // つながらない間は、残りの全部で時間切れを待たない。
    @Volatile private var offline = 0
    var shapes = IllustrationShapes()
        private set
    internal val cache = object : LruCache<String, Bitmap>(48 shl 20) {
        override fun sizeOf(key: String, value: Bitmap) = value.byteCount
    }

    /** 画像の表示だけが変わったとき。 */
    var onChange: () -> Unit = {}
    /** 取得が一通り終わったとき。shapes が変わっていれば組み直しが必要。 */
    var onSettled: () -> Unit = {}

    val failures get() = states.values.count { it == State.FAILED }
    fun state(url: String) = states[url] ?: State.WAITING

    /** 保存済みの画像の大きさを最初の組版に使い、開き直したときの組み直しをなくす。表示を始める前に呼ぶ。 */
    fun restore() {
        for (url in uses.map { it.second.url }.distinct()) files.cachedSize(url)?.let { finish(url, it) }
    }

    /** 読んでいる区間に近い画像から取得する。 */
    fun load(section: Int) {
        if (remaining > 0 || closed) return
        val urls = uses.sortedBy { abs(it.first - section) }.map { it.second.url }.distinct()
            .filter { state(it) != State.READY }
        if (urls.isEmpty()) return
        urls.forEach { states[it] = State.WAITING }
        remaining = urls.size
        offline = 0
        onChange()
        for (url in urls) network.execute {
            val size = if (offline >= 3) null else try {
                files.fetch(url).also { offline = 0 }
            } catch (error: Exception) {
                offline = if (error is InvalidIllustration) 0 else offline + 1
                null
            }
            post {
                finish(url, size)
                remaining--
                onChange()
                if (remaining == 0) onSettled()
            }
        }
    }

    private fun post(action: () -> Unit) = main.post { if (!closed) action() }

    internal fun decode(url: String, work: () -> Bitmap?, done: (Bitmap?) -> Unit) {
        if (closed) return
        decoder.execute {
            val image = try { work() } catch (_: OutOfMemoryError) { null }
            post {
                if (image == null) {
                    files.file(url).delete()
                    finish(url, null)
                    onChange()
                    if (remaining == 0) onSettled()
                }
                done(image)
            }
        }
    }

    private fun finish(url: String, size: ImageSize?) {
        val items = uses.map { it.second }.filter { it.url == url }
        if (size == null) {
            states[url] = State.FAILED
            if (items.any { it.small }) shapes = shapes.copy(missing = shapes.missing + url)
            return
        }
        states[url] = State.READY
        // HTML の大きさには誤記がある。縦横比が違うときは実際の画像に合わせる。
        val differs = items.any { item ->
            val known = item.size ?: return@any true
            abs(known.width * size.height - known.height * size.width) > 0.03f * known.width * size.height
        }
        shapes = shapes.copy(sizes = if (differs) shapes.sizes + (url to size) else shapes.sizes, missing = shapes.missing - url)
    }

    fun close() {
        closed = true
        network.shutdownNow()
        decoder.shutdownNow()
        main.removeCallbacksAndMessages(null)
    }
}

/** 組版済みの本文に渡す画像。取得中や失敗時の表示も同じ枠の画像にして、本文の配置を変えない。 */
class IllustrationPlates(
    context: Context,
    val items: List<List<IllustratedText.Item>>,
    private val store: IllustrationStore,
    private val textColor: Int,
    private val density: Float,
) {
    private val secondary = context.getColor(R.color.secondary)
    private val background = context.getColor(R.color.mist)
    private val pending = mutableSetOf<String>()
    var onDecode: () -> Unit = {}

    fun provider(section: Int): KumiNativeTextView.ImageProvider? =
        if (items.getOrNull(section).isNullOrEmpty()) null else KumiNativeTextView.ImageProvider { image(section, it) }

    /** 枠の中にタップで再試行できる表示を出しているか。 */
    fun canRetry(item: IllustratedText.Item) =
        !item.illustration.small && store.state(item.illustration.url) == IllustrationStore.State.FAILED

    private fun image(section: Int, asset: Int): Bitmap? {
        val item = items[section].getOrNull(asset) ?: return null
        val url = item.illustration.url
        val state = store.state(url)
        val key = "$url ${item.box} ${item.illustration.inline} $textColor $state"
        store.cache.get(key)?.let { return it }
        if (state != IllustrationStore.State.READY)
            return message(item, state == IllustrationStore.State.FAILED).also { store.cache.put(key, it) }
        if (pending.add(key)) store.decode(url, { plate(item) }) { image ->
            pending.remove(key)
            if (image != null) {
                store.cache.put(key, image)
                onDecode()
            }
        }
        // 保存済みの画像はすぐに表示できる。その間に読み込み中の文字がちらつかないよう、何も描かない。
        return EMPTY
    }

    private fun plate(item: IllustratedText.Item): Bitmap? {
        val box = item.box
        val frame = box.image
        val image = store.files.bitmap(item.illustration.url, frame.width() * density, frame.height() * density) ?: return null
        // 元の画素数を超える大きさでは描かない。余白を含む枠の画像がメモリを占有するのを抑える。
        val scale = (image.width / frame.width()).coerceIn(1f, density)
        // 取得した画像の縦横比が枠と違っても歪ませない。
        val ratio = minOf(frame.width() / image.width, frame.height() / image.height) * scale
        val width = image.width * ratio
        val height = image.height * ratio
        val x = (frame.centerX() * scale - width / 2).roundToInt().toFloat()
        val y = (frame.centerY() * scale - height / 2).roundToInt().toFloat()
        val target = RectF(x, y, x + width, y + height)
        val result = canvas(box.size, scale)
        val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
        if (item.illustration.inline) {
            Canvas(result).drawBitmap(tinted(image), null, target, paint)
        } else {
            // 透過画像の黒い線が、暗い背景に埋もれるのを防ぐ。
            Canvas(result).drawRect(target, Paint().apply { color = Color.WHITE })
            Canvas(result).drawBitmap(image, null, target, paint)
        }
        return result
    }

    private fun canvas(size: ImageSize, scale: Float) = Bitmap.createBitmap(
        ceil(size.width * scale).toInt().coerceAtLeast(1), ceil(size.height * scale).toInt().coerceAtLeast(1),
        Bitmap.Config.ARGB_8888)

    /** 文中の数式や梵字を、暗い画面でも本文と同じ色で読めるようにする。白い紙の部分は透明にする。 */
    private fun tinted(image: Bitmap): Bitmap {
        val pixels = IntArray(image.width * image.height)
        image.getPixels(pixels, 0, image.width, 0, 0, image.width, image.height)
        for (index in pixels.indices) {
            val pixel = pixels[index]
            val light = (Color.red(pixel) * 299 + Color.green(pixel) * 587 + Color.blue(pixel) * 114) / 1000
            val alpha = (255 - light) * Color.alpha(pixel) / 255
            pixels[index] = (textColor and 0xffffff) or (alpha shl 24)
        }
        return Bitmap.createBitmap(pixels, image.width, image.height, Bitmap.Config.ARGB_8888)
    }

    private fun message(item: IllustratedText.Item, failed: Boolean): Bitmap {
        // 小さな画像の枠には文字が入らない。失敗したときは本文に代替テキストを置く。
        if (item.illustration.small) return EMPTY
        val scale = density.coerceIn(1f, 2f)
        val size = item.box.size
        val result = canvas(size, scale)
        val canvas = Canvas(result)
        canvas.scale(scale, scale)
        // 小さめの図でも代替テキストを読めるよう、枠に余裕があれば広げる。
        val frame = RectF(item.box.image)
        frame.inset(minOf(0f, (frame.width() - minOf(size.width, 220f)) / 2),
            minOf(0f, (frame.height() - minOf(size.height, 150f)) / 2))
        canvas.drawRoundRect(frame, 6f, 6f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = background })
        val area = RectF(frame).apply { inset(10f, 10f) }
        if (area.width() < 1 || area.height() < 1) return result
        val text = SpannableStringBuilder(item.illustration.alt.ifEmpty { "挿絵" }).append("\n\n")
        val start = text.length
        text.append(if (failed) "画像を取得できませんでした。\nタップして再試行" else "画像を読み込んでいます…")
        text.setSpan(AbsoluteSizeSpan(13), start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        text.setSpan(ForegroundColorSpan(secondary), start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 14f; color = textColor }
        val layout = StaticLayout.Builder.obtain(text, 0, text.length, paint, area.width().toInt())
            .setAlignment(Layout.Alignment.ALIGN_CENTER).setEllipsize(TextUtils.TruncateAt.END)
            .setMaxLines((area.height() / 17).toInt().coerceAtLeast(1)).build()
        canvas.clipRect(area)
        canvas.translate(area.left, maxOf(area.top, area.centerY() - layout.height / 2f))
        layout.draw(canvas)
        return result
    }

    private companion object { val EMPTY: Bitmap = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888) }
}
