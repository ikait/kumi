@testable import Pine
import UIKit

private final class Pictures: PineNativeImageProvider {
    func image(forAssetId assetId: UInt32) -> UIImage? { nil }
}

/// 別の章にまとめた注を開き、注へ移動して元の位置へ戻るまでを確かめる。
final class NotesCheck {
    private let body: PineTextView
    private let root: UIViewController
    private let vertical: Bool
    private var focused = [String]()
    private var actions = [PineNativeAction.Kind]()

    init(_ body: PineTextView, in root: UIViewController, vertical: Bool) {
        self.body = body
        self.root = root
        self.vertical = vertical
    }

    static func sources(vertical: Bool) -> [String: String] {
        func page(_ content: String) -> String {
            "<html xmlns:epub='http://www.idpf.org/2007/ops'><head><style>.note {text-indent:0} p {text-indent:1em}</style></head>"
                + "<body style='writing-mode:\(vertical ? "vertical-rl" : "horizontal-tb")'>\(content)</body></html>"
        }
        let filler = String(repeating: "<p>雨の停車場で、傘を探す人がいた。灯りの下を、荷車がゆっくり過ぎていった。</p>", count: 12)
        return [
            "text/a.xhtml": page("<h2 id='top'>第一章　灯台</h2>" + filler
                + "<p>古い<ruby>灯台<rt>とうだい</rt></ruby>の鐘<a id='r1' epub:type='noteref' href='notes.xhtml#bell'>1</a>が、霧の夜にだけ鳴るという。</p>"
                + "<p>守り人<a data-pine-noteref='keeper'>2</a>の話、長い話<a data-pine-noteref='long'>3</a>、欠けた話<a data-pine-noteref='missing'>4</a>、"
                + "<a href='#top'>章の先頭</a>、<a href='notes.xhtml#list'>一覧</a>、<a href='https://example.org/#x'>外部</a>。</p>" + filler),
            "text/broken.xhtml": "<html><body><p id='keeper'>閉じていない",
            "text/b.xhtml": page("<h2>第二章　波止場</h2>" + filler),
            "text/notes.xhtml": page("<h2 id='list'>注</h2><ol>"
                + "<li id='bell' class='note'><ruby>鐘楼<rt>しょうろう</rt></ruby>の記録は<span data-pine-tcy='true'>12</span>冊ある。"
                + "<a href='https://example.org/'>目録</a>と守り人の注<a data-pine-noteref='keeper'>2</a>も参照。<a href='a.xhtml#r1'>戻る</a></li>"
                + "<li id='keeper'><p>守り人は三代続いた。</p><p>鐘の注<a data-pine-noteref='bell'>1</a>も参照。</p></li>"
                + "<li id='keeper'>後にある同じ識別子の注。</li>"
                + "<li id='long'>" + String(repeating: "<p>長い注の一段落。海図と日誌を読み比べると、霧の日の記述だけが食い違っている。</p>", count: 60) + "</li>"
                + "</ol>"),
        ]
    }

    /// `stop` の状態で画面を残す。
    @MainActor func run(stop: String) async throws {
        let sources = Self.sources(vertical: vertical)
        let document = try PineDocument(chapters: ["text/a.xhtml", "text/broken.xhtml", "text/b.xhtml", "text/notes.xhtml"]) {
            sources[$0]!
        }
        checkLookup(document, sources)

        var style = PineTextStyle()
        style.fontSize = 18
        style.lineHeight = 1.75
        body.style = style
        body.renderer.accessibilityNotificationObserver = { [weak self] _, element in
            if let label = (element as? UIAccessibilityElement)?.accessibilityLabel { self?.focused.append(label) }
        }
        let a = sources["text/a.xhtml"]!
        let first = offset("<a id='r1'", in: a)
        try body.show(document, at: PinePosition(chapter: "text/a.xhtml", offset: offset("古い", in: a)))
        let place = body.position!

        // 一文字の参照は、標準の画面を使うときだけ少し外れた位置からも開ける。
        let mark = body.renderer.nativeAccessibilityItems.first { $0.sourceStart == first && $0.action != nil }!
        let origin = body.renderer.visibleViewportRect.origin
        let beside = CGPoint(
            x: CGFloat(mark.x) - origin.x + (vertical ? CGFloat(mark.width) / 2 : CGFloat(mark.width) + 6),
            y: CGFloat(mark.y) - origin.y + (vertical ? CGFloat(mark.height) + 6 : CGFloat(mark.height) / 2))
        body.renderer.onAction = { [weak self] in self?.actions.append($0.kind); return true }
        precondition(!body.renderer.dispatchAction(at: beside, coordinateMode: .viewportTranslated))
        body.presentsNotes = true
        precondition(body.renderer.dispatchAction(at: beside, coordinateMode: .viewportTranslated))
        body.presentsNotes = false
        body.renderer.onAction = nil
        actions = []

        // 有効にするまでは、受け取り手のない操作に何もしない従来の動作のまま。
        precondition(!activate(first) && root.presentedViewController == nil)
        body.presentsNotes = true
        body.renderer.onAction = { [weak self] in self?.actions.append($0.kind); return true }
        precondition(activate(first) && root.presentedViewController == nil && actions == [.link(target: "notes.xhtml#bell")])
        body.renderer.onAction = { [weak self] in self?.actions.append($0.kind); return false }

        for link in ["<a data-pine-noteref='missing'", "<a href='#top'", "<a href='notes.xhtml#list'", "<a href='https"] {
            precondition(!activate(offset(link, in: a)) && root.presentedViewController == nil, link)
        }

        // 画像の番号は章ごとに付くので、別の章の注には表示中の章の画像を渡さない。
        let pictures = Pictures(), notePictures = Pictures()
        body.renderer.imageProvider = pictures
        precondition(activate(first))
        var screen = try await opened()
        precondition(page(screen).body.renderer.imageProvider == nil)
        screen.accessibilityPerformEscape()
        try await settle { self.root.presentedViewController == nil }
        body.noteImageProvider = { $0 == "text/notes.xhtml" ? notePictures : nil }
        precondition(activate(first))
        screen = try await opened()
        precondition(page(screen).body.renderer.imageProvider === notePictures)
        precondition(labels(screen).contains { $0.contains("冊ある") } && labels(screen).contains("12"), "\(labels(screen))")
        actions = []
        precondition(activate(offset("<a href='https", in: sources["text/notes.xhtml"]!), in: page(screen).body) == false)
        precondition(actions == [.link(target: "https://example.org/")])

        // 互いに参照する注をたどっても画面を増やさず、戻るリンクは閉じる操作として扱う。
        let notes = sources["text/notes.xhtml"]!
        precondition(activate(offset("<a data-pine-noteref='keeper'", in: notes), in: page(screen).body))
        try await settle { screen.viewControllers.count == 2 && screen.transitionCoordinator == nil }
        precondition(labels(screen).contains { $0.contains("三代続いた") })
        precondition(activate(offset("<a data-pine-noteref='bell'", in: notes), in: page(screen).body))
        try await settle { screen.viewControllers.count == 1 && screen.transitionCoordinator == nil }
        focused = []
        precondition(activate(offset("<a href='a.xhtml#r1'", in: notes), in: page(screen).body))
        try await settle { self.root.presentedViewController == nil && !self.focused.isEmpty }
        precondition(body.position == place && body.renderer.nativeAccessibilityItems.contains {
            $0.sourceStart == first && $0.action != nil && $0.label == focused.last
        }, "\(focused)")

        // 長い注は小さな画面の中で送れる。
        precondition(activate(offset("<a data-pine-noteref='long'", in: a)))
        screen = try await opened()
        let long = page(screen).body
        precondition(long.scrollView.contentSize.width > long.bounds.width * 2 || long.scrollView.contentSize.height > long.bounds.height * 2)
        precondition(screen.view.frame.height < root.view.bounds.height)
        screen.accessibilityPerformEscape()
        try await settle { self.root.presentedViewController == nil }

        // 別の章の注へ移動し、スクロール量まで元に戻る。
        let scroll = body.scrollView.contentOffset
        try await move(first)
        precondition(body.position?.chapter == "text/notes.xhtml" && body.canReturnFromNote)
        precondition(visible().contains { $0.contains("冊ある") }, "\(visible())")
        precondition(body.renderer.imageProvider === notePictures)
        focused = []
        precondition(body.returnFromNote() && !body.canReturnFromNote && !body.returnFromNote())
        precondition(body.renderer.imageProvider === pictures)
        try await settle { !self.focused.isEmpty }
        precondition(body.position == place && body.scrollView.contentOffset == scroll)

        // アプリが移動を引き受けると、SDK は表示中の章を変えない。
        var moves = [PinePosition]()
        body.onNoteMove = { moves.append($0); return true }
        try await move(first)
        precondition(body.position == place && body.returnFromNote())
        precondition(moves.map(\.chapter) == ["text/notes.xhtml", "text/a.xhtml"] && moves[1] == place)
        body.onNoteMove = nil

        // 注の章でも、本文へ戻るリンクから参照元へ戻れる。別の文書を表示したら戻り先を捨てる。
        try await move(first)
        precondition(activate(offset("<a href='a.xhtml#r1'", in: notes)) && body.position == place)
        try await move(first)
        try body.setXhtml("<body><p>別の本文</p></body>")
        precondition(!body.canReturnFromNote)

        // 章を指定せずに表示した本文でも、書式を変えた後に参照元へ戻れる。
        let single = "<body><p>本文<a data-pine-noteref='n'>1</a>。</p><p id='n'>同じ本文にある注。</p></body>"
        try body.setXhtml(single)
        body.layoutIfNeeded()
        try await move(offset("<a data-pine-noteref='n'", in: single))
        body.style.fontSize = 22
        precondition(body.position == nil && body.canReturnFromNote)
        precondition(body.returnFromNote() && !body.canReturnFromNote && body.text == single)
        body.style = style

        // 章の一覧が同じでも、別の文書に替えたら前の文書へは戻らない。
        try body.show(document, at: place)
        try await move(first)
        try body.show(document, at: place)
        precondition(body.canReturnFromNote)
        try body.show(PineDocument(chapters: document.chapters) { sources[$0]! }, at: place)
        precondition(!body.canReturnFromNote)

        // 文書が画像を持つときは、注にも移動先にもその章の画像を使う。
        let chapterPictures = ["text/a.xhtml": Pictures(), "text/notes.xhtml": Pictures()]
        var illustrated = document
        illustrated.images = { chapterPictures[$0]! }
        try body.show(illustrated, at: place)
        precondition(activate(first))
        screen = try await opened()
        precondition(page(screen).body.renderer.imageProvider === chapterPictures["text/notes.xhtml"])
        screen.accessibilityPerformEscape()
        try await settle { self.root.presentedViewController == nil }
        try await move(first)
        precondition(body.renderer.imageProvider === chapterPictures["text/notes.xhtml"])
        precondition(body.returnFromNote() && body.renderer.imageProvider === chapterPictures["text/a.xhtml"])

        try await checkBook(document, first: first)
        try body.show(document, at: place)
        if stop == "note" {
            precondition(activate(first))
            _ = try await opened()
        } else if stop == "moved" {
            try await move(first)
        } else {
            try await move(first)
            precondition(body.returnFromNote())
        }
        try await Task.sleep(nanoseconds: 300_000_000)
    }

    private func checkLookup(_ document: PineDocument, _ sources: [String: String]) {
        let a = "text/a.xhtml"
        let note = document.note(for: "notes.xhtml#bell", from: a)!
        precondition(note.text.hasPrefix("鐘楼の記録は12冊ある。目録と守り人の注"), note.text)
        precondition(note.position == PinePosition(chapter: "text/notes.xhtml", offset: note.offset))
        let from = offset("<li id='bell'", in: sources["text/notes.xhtml"]!)
        precondition(note.offset >= from && note.offset < from + 60)
        // 壊れた章は飛ばし、同じ識別子は文書順で先のものを選ぶ。
        precondition(document.note(for: "keeper", from: a)?.text.hasPrefix("守り人は三代続いた。\n鐘の注") == true)
        precondition(document.note(for: "keeper", from: "text/notes.xhtml")?.chapter == "text/notes.xhtml")
        precondition(document.note(for: "../text/./notes.xhtml#%62ell", from: a) == note)
        for missing in ["missing", "notes.xhtml#missing", "none.xhtml#bell", "", "#"] {
            precondition(document.note(for: missing, from: a) == nil, missing)
        }
        precondition(document.note(for: "bell", from: "unknown") == nil)
        let label = PineTextView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
        try! label.show(note)
        precondition(label.renderer.nativeAccessibilityItems.contains { $0.label.contains("鐘楼") })
        precondition(!label.renderer.nativeAccessibilityItems.contains { $0.label.contains("三代") })
        label.style.fontSize = 24
        precondition(!label.renderer.nativeAccessibilityItems.contains { $0.label.contains("三代") })
    }

    /// 通しページの本では、注と参照元を含むページへ移る。差し替えた章の注も探す。
    @MainActor private func checkBook(_ document: PineDocument, first: UInt32) async throws {
        let sources = Self.sources(vertical: vertical)
        let readable = try PineDocument(chapters: document.chapters.filter { $0 != "text/broken.xhtml" }) { sources[$0]! }
        let book = try PineBook(readable, style: body.style, size: body.bounds.size)
        try book.replaceChapter("text/notes.xhtml", with: sources["text/notes.xhtml"]!
            .replacingOccurrences(of: "の記録は", with: "の台帳は"))
        let start = book.pageNumber(at: PinePosition(chapter: "text/a.xhtml", offset: first))!
        let style = body.style
        try body.show(book, page: start)
        let scroll = body.scrollView.contentOffset
        precondition(activate(first))
        let screen = try await opened()
        precondition(labels(screen).contains { $0.contains("台帳") }, "\(labels(screen))")
        press("注へ移動", screen.topViewController!.toolbarItems!)
        try await settle { self.root.presentedViewController == nil && self.body.canReturnFromNote }
        precondition(body.position?.chapter == "text/notes.xhtml")
        precondition(body.returnFromNote() && body.scrollView.contentOffset == scroll)
        body.style = style
    }

    private func offset(_ text: String, in source: String) -> UInt32 {
        UInt32(source[..<source.range(of: text)!.lowerBound].unicodeScalars.count)
    }

    private func page(_ screen: UINavigationController) -> PineNotePage { screen.topViewController as! PineNotePage }
    private func labels(_ screen: UINavigationController) -> [String] {
        page(screen).body.renderer.nativeAccessibilityItems.map(\.label)
    }
    private func visible() -> [String] {
        let area = body.renderer.visibleViewportRect
        return body.renderer.nativeAccessibilityItems.filter {
            area.intersects(CGRect(x: CGFloat($0.x), y: CGFloat($0.y), width: CGFloat($0.width), height: CGFloat($0.height)))
        }.map(\.label)
    }

    /// 読み上げの操作と同じ入口から参照を開く。
    private func activate(_ offset: UInt32, in view: PineTextView? = nil) -> Bool {
        let renderer = (view ?? body).renderer
        guard let index = renderer.nativeAccessibilityItems.firstIndex(where: { $0.sourceStart == offset && $0.action != nil })
        else { fatalError("no reference at \(offset)") }
        return (renderer.accessibilityElement(at: index) as! UIAccessibilityElement).accessibilityActivate()
    }

    @MainActor private func opened() async throws -> UINavigationController {
        try await settle {
            guard let screen = self.root.presentedViewController as? UINavigationController else { return false }
            return !screen.isBeingPresented && !self.labels(screen).isEmpty
        }
        return root.presentedViewController as! UINavigationController
    }

    @MainActor private func move(_ reference: UInt32) async throws {
        precondition(activate(reference))
        press("注へ移動", try await opened().topViewController!.toolbarItems!)
        try await settle { self.root.presentedViewController == nil && self.body.canReturnFromNote }
    }

    private func press(_ title: String, _ items: [UIBarButtonItem]) {
        guard #available(iOS 16, *) else { fatalError("the check needs iOS 16") }
        items.first { $0.title == title }!.primaryAction!.performWithSender(nil, target: nil)
    }

    @MainActor private func settle(_ done: () -> Bool) async throws {
        for _ in 0..<150 {
            if done() { return }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        preconditionFailure("timed out")
    }
}
