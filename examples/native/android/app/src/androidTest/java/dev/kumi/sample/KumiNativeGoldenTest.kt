package dev.kumi.sample

import android.content.res.Configuration
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.util.DisplayMetrics
import android.view.View
import android.view.ViewGroup
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlin.math.abs
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import dev.kumi.KumiNativeRenderer
import dev.kumi.KumiNativeScrollView

internal data class KumiNativeGoldenDiff(
    val changedPixelRatio: Double,
    val meanAbsoluteChannelDifference: Double,
) {
    val passes: Boolean
        get() = changedPixelRatio <= MAX_CHANGED_PIXEL_RATIO &&
            meanAbsoluteChannelDifference <= MAX_MEAN_ABSOLUTE_CHANNEL_DIFFERENCE

    companion object {
        const val CHANNEL_CHANGE_THRESHOLD = 16
        const val MAX_CHANGED_PIXEL_RATIO = 0.005
        const val MAX_MEAN_ABSOLUTE_CHANNEL_DIFFERENCE = 1.0

        fun compare(actual: Bitmap, expected: Bitmap): KumiNativeGoldenDiff {
            require(actual.width == expected.width && actual.height == expected.height) {
                "golden dimensions differ: actual=${actual.width}x${actual.height}, " +
                    "expected=${expected.width}x${expected.height}"
            }

            val pixelCount = actual.width * actual.height
            val actualPixels = IntArray(pixelCount)
            val expectedPixels = IntArray(pixelCount)
            actual.getPixels(actualPixels, 0, actual.width, 0, 0, actual.width, actual.height)
            expected.getPixels(expectedPixels, 0, expected.width, 0, 0, expected.width, expected.height)

            var changedPixels = 0
            var absoluteChannelDifference = 0L
            for (index in 0 until pixelCount) {
                val red = abs(Color.red(actualPixels[index]) - Color.red(expectedPixels[index]))
                val green = abs(Color.green(actualPixels[index]) - Color.green(expectedPixels[index]))
                val blue = abs(Color.blue(actualPixels[index]) - Color.blue(expectedPixels[index]))
                if (maxOf(red, green, blue) > CHANNEL_CHANGE_THRESHOLD) {
                    changedPixels += 1
                }
                absoluteChannelDifference += red + green + blue
            }

            return KumiNativeGoldenDiff(
                changedPixelRatio = changedPixels.toDouble() / pixelCount,
                meanAbsoluteChannelDifference =
                    absoluteChannelDifference.toDouble() / (pixelCount * 3),
            )
        }
    }
}

@RunWith(AndroidJUnit4::class)
class KumiNativeGoldenTest {
    @Test
    fun diffAcceptsSmallAntialiasingVariation() {
        val expected = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888).apply {
            eraseColor(Color.WHITE)
        }
        val actual = expected.copy(Bitmap.Config.ARGB_8888, true).apply {
            setPixel(0, 0, Color.rgb(240, 240, 240))
        }

        assertTrue(KumiNativeGoldenDiff.compare(actual, expected).passes)
    }

    @Test
    fun diffRejectsMissingContent() {
        val expected = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888).apply {
            eraseColor(Color.WHITE)
        }
        val actual = expected.copy(Bitmap.Config.ARGB_8888, true)
        for (y in 0 until 20) {
            for (x in 0 until 20) {
                actual.setPixel(x, y, Color.BLACK)
            }
        }

        assertTrue(!KumiNativeGoldenDiff.compare(actual, expected).passes)
    }

    @Test
    fun horizontalViewMatchesGolden() {
        captureAndCompare("horizontal", KumiNativeRenderer.sampleXhtmlFixture)
    }

    @Test
    fun verticalViewMatchesGolden() {
        captureAndCompare("vertical", KumiNativeRenderer.verticalXhtmlFixture)
    }

    private fun captureAndCompare(name: String, fixture: String) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val updateGoldens = InstrumentationRegistry.getArguments()
            .getString("kumiUpdateGoldens") == "true"
        val targetContext = instrumentation.targetContext
        val configuration = Configuration(targetContext.resources.configuration).apply {
            densityDpi = DisplayMetrics.DENSITY_DEFAULT
        }
        val mdpiContext = targetContext.createConfigurationContext(configuration)
        lateinit var capture: Bitmap

        val intent = Intent(
            ApplicationProvider.getApplicationContext(),
            KumiNativeDemoActivity::class.java,
        ).putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = KumiNativeScrollView(mdpiContext).apply {
                    setBackgroundColor(Color.WHITE)
                }
                activity.setContentView(
                    scrollView,
                    ViewGroup.LayoutParams(CAPTURE_WIDTH, CAPTURE_HEIGHT),
                )
                layoutAtCaptureSize(scrollView)
                scrollView.setXhtml(fixture)
                layoutAtCaptureSize(scrollView)

                capture = Bitmap.createBitmap(
                    CAPTURE_WIDTH,
                    CAPTURE_HEIGHT,
                    Bitmap.Config.ARGB_8888,
                )
                capture.eraseColor(Color.WHITE)
                scrollView.draw(Canvas(capture))
                assertTrue("$name capture has no text callbacks", scrollView.textView.lastFrameTextRunCount > 0)
                assertTrue(
                    "$name accessibility extraction was eager",
                    scrollView.textView.nativeAccessibilityExtractionCount == 0,
                )
                val accessibilityItems = scrollView.textView.nativeAccessibilityItems
                assertTrue(
                    "$name first accessibility query did not extract exactly once",
                    scrollView.textView.nativeAccessibilityExtractionCount == 1,
                )
                assertTrue("$name capture has no accessibility items", accessibilityItems.isNotEmpty())
                assertTrue(
                    "$name capture has an empty accessibility label",
                    accessibilityItems.all { it.label.isNotEmpty() },
                )
                assertTrue(
                    "$name accessibility host has the wrong child count",
                    scrollView.textView.accessibilityNodeProvider
                        .createAccessibilityNodeInfo(View.NO_ID)
                        ?.childCount == accessibilityItems.size,
                )
                assertTrue(
                    "$name provider host query re-extracted accessibility items",
                    scrollView.textView.nativeAccessibilityExtractionCount == 1,
                )
            }
        }

        val outputDirectory = File(targetContext.getExternalFilesDir(null), "native-goldens")
        outputDirectory.mkdirs()
        val output = File(outputDirectory, "android-api36-$name.png")
        output.outputStream().use { stream ->
            check(capture.compress(Bitmap.CompressFormat.PNG, 100, stream))
        }

        if (!updateGoldens) {
            val assetName = "android-api36/android-api36-$name.png"
            val expected = instrumentation.context.assets.open(assetName).use(BitmapFactory::decodeStream)
            val diff = KumiNativeGoldenDiff.compare(capture, expected)
            assertTrue(
                "$name golden differs: changedPixelRatio=${diff.changedPixelRatio}, " +
                    "meanAbsoluteChannelDifference=${diff.meanAbsoluteChannelDifference}",
                diff.passes,
            )
        }
    }

    private fun layoutAtCaptureSize(view: View) {
        view.measure(
            View.MeasureSpec.makeMeasureSpec(CAPTURE_WIDTH, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(CAPTURE_HEIGHT, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, CAPTURE_WIDTH, CAPTURE_HEIGHT)
    }

    companion object {
        private const val CAPTURE_WIDTH = 390
        private const val CAPTURE_HEIGHT = 844
    }
}
