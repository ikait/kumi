package dev.pine.sample

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import kotlin.math.ceil

@RunWith(AndroidJUnit4::class)
class TypographyGalleryTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    /** 全見本を両方の組み方向で開く。各紙面の画像は目視用に外部ファイル領域へ残す。 */
    @Test
    fun showsEverySampleInBothDirections() {
        val folder = File(instrumentation.targetContext.getExternalFilesDir(null), "gallery")
        folder.deleteRecursively()
        assertTrue(folder.mkdirs())
        ActivityScenario.launch(TypographyGalleryActivity::class.java).use { scenario ->
            lateinit var activity: TypographyGalleryActivity
            scenario.onActivity { activity = it }
            instrumentation.waitForIdleSync()
            assertTrue(activity.samples.isNotEmpty())
            for ((index, sample) in activity.samples.withIndex()) {
                for (vertical in listOf(false, true)) {
                    val name = "${sample.id}-${if (vertical) "vertical" else "horizontal"}"
                    instrumentation.runOnMainSync { activity.show(index, vertical) }
                    instrumentation.waitForIdleSync()
                    assertNull(name, activity.failure)
                    val labels = StringBuilder()
                    var pages = 0
                    instrumentation.runOnMainSync {
                        val body = activity.body
                        val length = if (vertical) body.scrollView.width.toFloat() / body.width
                            else body.renderer.contentHeight.toFloat() / body.height
                        pages = ceil(length - 0.01f).toInt().coerceAtLeast(1)
                    }
                    for (page in 0 until pages) {
                        instrumentation.runOnMainSync { labels.append(checkPage(activity, vertical, page, name)) }
                        // スクロールと選択欄の動きが画面に反映される前に撮ると、一つ前の紙面が写る。
                        SystemClock.sleep(500)
                        val shot = instrumentation.uiAutomation.takeScreenshot()
                        File(folder, "$name-${page + 1}.png").outputStream().use {
                            shot.compress(Bitmap.CompressFormat.PNG, 100, it)
                        }
                    }
                    for (text in sample.expect) assertTrue("$name: 「$text」が表示されていません", text in labels)
                }
            }
        }
    }

    private fun checkPage(activity: TypographyGalleryActivity, vertical: Boolean, page: Int, name: String): String {
        val body = activity.body
        // 縦書きの先頭は右端にある。
        if (vertical) body.horizontalScrollView.scrollTo(body.scrollView.width - (page + 1) * body.width, 0)
        else body.scrollView.scrollTo(0, page * body.height)
        val bitmap = Bitmap.createBitmap(body.width, body.height, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.WHITE)
        body.draw(Canvas(bitmap))
        val pixels = IntArray(bitmap.width * bitmap.height)
        bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
        assertTrue("$name: ${page + 1} 枚目に何も描かれていません", pixels.any { Color.green(it) < 160 })
        val density = activity.resources.displayMetrics.density
        return body.renderer.nativeAccessibilityItems.joinToString("\n") { item ->
            val (start, end) = if (vertical) item.y to item.y + item.height else item.x to item.x + item.width
            val limit = (if (vertical) body.height else body.width) / density
            assertTrue("$name: 紙面からはみ出しています ${item.label}", start >= -0.5f && end <= limit + 0.5f)
            item.label
        }
    }
}
