package dev.kumi.consumer

import android.app.Activity
import android.graphics.Rect
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inspector.WindowInspector
import android.widget.TextView
import dev.kumi.KumiBook
import dev.kumi.KumiDocument
import dev.kumi.KumiPosition
import dev.kumi.KumiTextStyle
import dev.kumi.KumiTextView
import dev.kumi.note
import dev.kumi.sample.NativeAction
import dev.kumi.sample.KumiNativeTextView
import java.util.concurrent.FutureTask

/** 別の章にまとめた注を開き、注へ移動して元の位置へ戻るまでを確かめる。背景のスレッドで [run] を呼ぶ。 */
class NotesCheck(private val activity: Activity, private val body: KumiTextView, private val vertical: Boolean) {
    private val actions = ArrayList<NativeAction.Kind>()
    private val names = listOf("text/a.xhtml", "text/broken.xhtml", "text/b.xhtml", "text/notes.xhtml")

    private val sources = run {
        fun page(content: String) =
            "<html xmlns:epub='http://www.idpf.org/2007/ops'><head><style>.note {text-indent:0} p {text-indent:1em}</style></head>" +
                "<body style='writing-mode:${if (vertical) "vertical-rl" else "horizontal-tb"}'>$content</body></html>"
        val filler = "<p>雨の停車場で、傘を探す人がいた。灯りの下を、荷車がゆっくり過ぎていった。</p>".repeat(12)
        mapOf(
            names[0] to page("<h2 id='top'>第一章　灯台</h2>" + filler +
                "<p>古い<ruby>灯台<rt>とうだい</rt></ruby>の鐘<a id='r1' epub:type='noteref' href='notes.xhtml#bell'>1</a>が、霧の夜にだけ鳴るという。</p>" +
                "<p>守り人<a data-kumi-noteref='keeper'>2</a>の話、長い話<a data-kumi-noteref='long'>3</a>、欠けた話<a data-kumi-noteref='missing'>4</a>、" +
                "<a href='#top'>章の先頭</a>、<a href='notes.xhtml#list'>一覧</a>、<a href='https://example.org/#x'>外部</a>。</p>" + filler),
            names[1] to "<html><body><p id='keeper'>閉じていない",
            names[2] to page("<h2>第二章　波止場</h2>$filler"),
            names[3] to page("<h2 id='list'>注</h2><ol>" +
                "<li id='bell' class='note'><ruby>鐘楼<rt>しょうろう</rt></ruby>の記録は<span data-kumi-tcy='true'>12</span>冊ある。" +
                "<a href='https://example.org/'>目録</a>と守り人の注<a data-kumi-noteref='keeper'>2</a>も参照。<a href='a.xhtml#r1'>戻る</a></li>" +
                "<li id='keeper'><p>守り人は三代続いた。</p><p>鐘の注<a data-kumi-noteref='bell'>1</a>も参照。</p></li>" +
                "<li id='keeper'>後にある同じ識別子の注。</li>" +
                "<li id='long'>" + "<p>長い注の一段落。海図と日誌を読み比べると、霧の日の記述だけが食い違っている。</p>".repeat(60) + "</li></ol>"),
        )
    }
    private val document = KumiDocument(names) { sources.getValue(it) }
    private val notes = sources.getValue(names[3])

    /** [stop] の状態で画面を残す。 */
    fun run(stop: String) {
        checkLookup()
        val a = sources.getValue(names[0])
        val first = offset("<a id='r1'", a)
        ui {
            body.style = KumiTextStyle(fontSize = 18f, lineHeight = 1.75f)
            body.show(document, KumiPosition(names[0], offset("古い", a)))
        }
        settle { ready(body) }
        val place = ui { checkNotNull(body.position) }

        // 一文字の参照は、標準の画面を使うときだけ少し外れた位置からも開ける。
        ui {
            body.renderer.onAction = { actions.add(it.kind); true }
            tapBeside(first)
            check(actions.isEmpty())
            body.presentsNotes = true
            tapBeside(first)
            check(actions.size == 1)
            body.presentsNotes = false
            body.renderer.onAction = null
            actions.clear()
        }

        // 有効にするまでは、受け取り手のない操作に何もしない従来の動作のまま。
        ui {
            check(!activate(first) && screen() == null)
            body.presentsNotes = true
            body.renderer.onAction = { actions.add(it.kind); true }
            check(activate(first) && screen() == null && actions == listOf(NativeAction.Kind.Link("notes.xhtml#bell")))
            body.renderer.onAction = { actions.add(it.kind); false }
            for (link in listOf("<a data-kumi-noteref='missing'", "<a href='#top'", "<a href='notes.xhtml#list'", "<a href='https")) {
                check(!activate(offset(link, a)) && screen() == null) { link }
            }
        }
        // 画像の番号は章ごとに付くので、別の章の注には表示中の章の画像を渡さない。
        val pictures = KumiNativeTextView.ImageProvider { null }
        val notePictures = KumiNativeTextView.ImageProvider { null }
        ui {
            body.renderer.imageProvider = pictures
            check(activate(first))
        }
        opened()
        ui { check(page().renderer.imageProvider == null) }
        press("閉じる")
        settle { screen() == null }
        ui {
            body.noteImageProvider = { if (it == names[3]) notePictures else null }
            check(activate(first))
        }
        opened()
        ui {
            check(page().renderer.imageProvider === notePictures)
            check(labels().any { "冊ある" in it } && "12" in labels()) { labels().toString() }
            actions.clear()
            check(!activate(offset("<a href='https", notes), page()))
            check(actions == listOf(NativeAction.Kind.Link("https://example.org/")))
            // 互いに参照する注をたどっても画面を増やさず、戻るリンクは閉じる操作として扱う。
            check(activate(offset("<a data-kumi-noteref='keeper'", notes), page()))
        }
        settle { ready(page()) && labels().any { "三代続いた" in it } }
        ui { check(activate(offset("<a data-kumi-noteref='bell'", notes), page())) }
        settle { ready(page()) && labels().any { "冊ある" in it } }
        ui {
            check(find("前の注") == null)
            check(activate(offset("<a href='a.xhtml#r1'", notes), page()))
        }
        settle { screen() == null && isFocused(first) }
        ui { check(body.position == place) }

        // 長い注は小さな画面の中で送れる。
        ui { check(activate(offset("<a data-kumi-noteref='long'", a))) }
        opened()
        ui {
            val long = page()
            check(if (vertical) long.renderer.width > long.width * 2 else long.renderer.contentHeight > long.height * 2)
            // 横向きの低い画面では、本文が隠れないよう半分より広げる。それでも参照元の画面は覆い切らない。
            val density = body.resources.displayMetrics.density
            val low = body.rootView.height < 640 * density
            check(checkNotNull(screen()).height < if (low) 330 * density else body.rootView.height * 0.6f)
        }
        press("閉じる")
        settle { screen() == null }

        // 別の章の注へ移動し、スクロール量まで元に戻る。
        val scroll = ui { body.horizontalScrollView.scrollX to body.scrollView.scrollY }
        fun restored() = ready(body) && body.position == place &&
            scroll == (body.horizontalScrollView.scrollX to body.scrollView.scrollY)
        move(first)
        ui {
            check(body.position?.chapter == names[3])
            check(body.renderer.nativeAccessibilityItems.any { "冊ある" in it.label })
            check(body.renderer.imageProvider === notePictures)
            check(body.returnFromNote() && !body.canReturnFromNote && !body.returnFromNote())
            check(body.renderer.imageProvider === pictures)
        }
        settle { restored() && isFocused(first) }

        // アプリが移動を引き受けると、SDK は表示中の章を変えない。
        val moves = ArrayList<KumiPosition>()
        ui { body.onNoteMove = { moves.add(it); true } }
        move(first)
        ui {
            check(body.position == place && body.returnFromNote())
            check(moves.map { it.chapter } == listOf(names[3], names[0]) && moves[1] == place)
            body.onNoteMove = null
        }

        // 注の章でも、本文へ戻るリンクから参照元へ戻れる。別の本文を表示したら戻り先を捨てる。
        move(first)
        ui { check(activate(offset("<a href='a.xhtml#r1'", notes))) }
        settle { restored() }
        move(first)
        ui {
            body.setXhtml("<body><p>別の本文</p></body>")
            check(!body.canReturnFromNote)
        }
        settle { ready(body) }

        // 章を指定せずに表示した本文でも、書式を変えた後に参照元へ戻れる。
        val single = "<body><p>本文<a data-kumi-noteref='n'>1</a>。</p><p id='n'>同じ本文にある注。</p></body>"
        val style = ui { body.style }
        ui { body.setXhtml(single) }
        settle { ready(body) }
        move(offset("<a data-kumi-noteref='n'", single))
        ui {
            body.style = style.copy(fontSize = 22f)
            check(body.position == null && body.canReturnFromNote)
        }
        settle { ready(body) }
        ui {
            check(body.returnFromNote() && !body.canReturnFromNote && body.text == single)
            body.style = style
        }
        settle { ready(body) }

        // 章の一覧が同じでも、別の文書に替えたら前の文書へは戻らない。
        ui { body.show(document, place) }
        settle { ready(body) }
        move(first)
        ui {
            body.show(document, place)
            check(body.canReturnFromNote)
            body.show(KumiDocument(names) { sources.getValue(it) }, place)
            check(!body.canReturnFromNote)
        }
        settle { ready(body) }

        checkBook(first)
        ui { body.show(document, place) }
        settle { ready(body) }
        when (stop) {
            "note" -> {
                ui { check(activate(first)) }
                opened()
            }
            "moved" -> move(first)
            else -> {
                move(first)
                ui { check(body.returnFromNote()) }
                settle { ready(body) && isFocused(first) }
            }
        }
    }

    private fun checkLookup() {
        fun find(reference: String, from: String = names[0]) = document.note(reference, from)
        val note = checkNotNull(find("notes.xhtml#bell"))
        check(note.text.startsWith("鐘楼の記録は12冊ある。目録と守り人の注")) { note.text }
        check(note.position == KumiPosition(names[3], note.offset))
        check(note.offset - offset("<li id='bell'", notes) in 0..59)
        // 壊れた章は飛ばし、同じ識別子は文書順で先のものを選ぶ。
        check(find("keeper")?.text?.startsWith("守り人は三代続いた。\n鐘の注") == true) { find("keeper")?.text.toString() }
        check(find("keeper", names[3])?.chapter == names[3])
        check(find("../text/./notes.xhtml#%62ell")?.offset == note.offset)
        for (missing in listOf("missing", "notes.xhtml#missing", "none.xhtml#bell", "", "#")) check(find(missing) == null)
        check(find("bell", "unknown") == null)
    }

    /** 通しページの本では、注と参照元を含むページへ移る。差し替えた章の注も探す。 */
    private fun checkBook(first: Int) {
        val style = ui { body.style }
        val readable = KumiDocument(names - names[1]) { sources.getValue(it) }
        val book = KumiBook(readable, style, body.width, body.height, activity.resources.displayMetrics.density)
        book.replaceChapter(names[3], notes.replace("の記録は", "の台帳は"))
        ui { body.show(book, checkNotNull(book.pageNumber(KumiPosition(names[0], first)))) }
        settle { ready(body) }
        val place = ui { body.position }
        ui { check(activate(first)) }
        opened()
        ui { check(labels().any { "台帳" in it }) { labels().toString() } }
        press("注へ移動")
        settle { screen() == null && body.canReturnFromNote && ready(body) }
        ui { check(body.position?.chapter == names[3] && body.returnFromNote()) }
        settle { ready(body) && body.position == place }
        ui { body.style = style }
        book.close()
    }

    private fun offset(text: String, source: String): Int {
        val index = source.indexOf(text)
        check(index >= 0)
        return source.codePointCount(0, index)
    }

    private fun ready(view: KumiTextView) = view.width > 0 && !view.isLayoutRequested &&
        !view.horizontalScrollView.isLayoutRequested && view.renderer.nativeAccessibilityItems.isNotEmpty()

    /** 読み上げの操作と同じ入口。仮想要素の番号は公開されないため、位置で対応を調べる。 */
    private fun node(offset: Int, view: KumiTextView): Pair<Int, AccessibilityNodeInfo>? {
        val item = view.renderer.nativeAccessibilityItems.firstOrNull { it.sourceStart == offset && it.actionId != 0uL } ?: return null
        val density = activity.resources.displayMetrics.density
        val x = ((item.x + item.width / 2) * density).toInt()
        val y = ((item.y + item.height / 2) * density).toInt()
        for (id in 1..20_000) {
            val node = view.renderer.accessibilityNodeProvider.createAccessibilityNodeInfo(id) ?: continue
            val box = Rect().also(node::getBoundsInParent)
            if (node.isClickable && box.contains(x, y)) return id to node
        }
        return null
    }

    private fun tapBeside(offset: Int) {
        val item = body.renderer.nativeAccessibilityItems.first { it.sourceStart == offset && it.actionId != 0uL }
        val density = activity.resources.displayMetrics.density
        val x = (item.x + if (vertical) item.width / 2 else item.width + 6) * density - body.horizontalScrollView.scrollX
        val y = (item.y + if (vertical) item.height + 6 else item.height / 2) * density - body.scrollView.scrollY
        val start = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
            val event = MotionEvent.obtain(start, start + 20, action, x, y, 0)
            body.dispatchTouchEvent(event)
            event.recycle()
        }
    }

    private fun activate(offset: Int, view: KumiTextView = body): Boolean {
        val (id, _) = checkNotNull(node(offset, view)) { "no reference at $offset" }
        return view.renderer.accessibilityNodeProvider.performAction(id, AccessibilityNodeInfo.ACTION_CLICK, null)
    }

    private fun isFocused(offset: Int) = node(offset, body)?.second?.isAccessibilityFocused == true

    private fun screen(): View? = WindowInspector.getGlobalWindowViews()
        .firstOrNull { it !== activity.window.decorView && it.isAttachedToWindow }

    private fun all(view: View): List<View> =
        listOf(view) + if (view is ViewGroup) (0 until view.childCount).flatMap { all(view.getChildAt(it)) } else emptyList()

    private fun find(label: String) = screen()?.let(::all)
        ?.firstOrNull { it is TextView && it.text.toString() == label && it.isShown }

    private fun page() = all(checkNotNull(screen())).filterIsInstance<KumiTextView>().last { it.isShown }
    private fun labels() = page().renderer.nativeAccessibilityItems.map { it.label }

    private fun opened() = settle { screen()?.hasWindowFocus() == true && ready(page()) }
    private fun press(label: String) = ui { check(checkNotNull(find(label)).performClick()) }
    private fun move(reference: Int) {
        ui { check(activate(reference)) }
        opened()
        press("注へ移動")
        settle { screen() == null && body.canReturnFromNote && ready(body) }
    }

    private fun <T> ui(action: () -> T): T {
        val task = FutureTask(action)
        activity.runOnUiThread(task)
        return task.get()
    }

    private fun settle(done: () -> Boolean) {
        // 起動直後のエミュレーターでは、新しい画面に入力先が移るまで 5 秒以上かかることがある。
        repeat(1000) {
            if (ui(done)) return
            Thread.sleep(20)
        }
        error("timed out")
    }
}
