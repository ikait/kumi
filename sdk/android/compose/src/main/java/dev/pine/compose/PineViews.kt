package dev.pine.compose

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import dev.pine.PineLabel
import dev.pine.PineTextStyle
import dev.pine.PineTextView

@Composable
fun PineLabelView(text: String, modifier: Modifier = Modifier, style: PineTextStyle = PineTextStyle(), lines: Int = 0) {
    AndroidView(factory = { PineLabel(it) }, modifier = modifier, update = {
        it.style = style
        it.maxLines = lines
        it.text = text
    })
}

@Composable
fun PineReaderView(text: String, modifier: Modifier = Modifier, style: PineTextStyle = PineTextStyle()) {
    AndroidView(factory = { PineTextView(it) }, modifier = modifier, update = {
        it.style = style
        if (it.text != text) it.text = text
    })
}
