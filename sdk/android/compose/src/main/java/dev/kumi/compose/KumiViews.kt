package dev.kumi.compose

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import dev.kumi.KumiLabel
import dev.kumi.KumiTextStyle
import dev.kumi.KumiTextView

@Composable
fun KumiLabelView(text: String, modifier: Modifier = Modifier, style: KumiTextStyle = KumiTextStyle(), lines: Int = 0) {
    AndroidView(factory = { KumiLabel(it) }, modifier = modifier, update = {
        it.style = style
        it.maxLines = lines
        it.text = text
    })
}

@Composable
fun KumiReaderView(text: String, modifier: Modifier = Modifier, style: KumiTextStyle = KumiTextStyle()) {
    AndroidView(factory = { KumiTextView(it) }, modifier = modifier, update = {
        it.style = style
        if (it.text != text) it.text = text
    })
}
