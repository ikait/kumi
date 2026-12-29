#if canImport(UIKit)
import UIKit
import PineFFI

#if targetEnvironment(simulator)

private final class PineGoldenTapGestureRecognizer: UITapGestureRecognizer {
    private var suppliedState: UIGestureRecognizer.State
    private let suppliedLocation: CGPoint

    init(state: UIGestureRecognizer.State, location: CGPoint) {
        suppliedState = state
        suppliedLocation = location
        super.init(target: nil, action: nil)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is unavailable")
    }

    override var state: UIGestureRecognizer.State {
        get { suppliedState }
        set { suppliedState = newValue }
    }

    override func location(in view: UIView?) -> CGPoint {
        suppliedLocation
    }
}

struct PineNativeGoldenDiffResult {
    let changedPixelRatio: Double
    let meanAbsoluteChannelDifference: Double

    var passes: Bool {
        changedPixelRatio <= 0.005 && meanAbsoluteChannelDifference <= 1.0
    }
}

enum PineNativeGoldenCapture {
    private static let width = 390
    private static let height = 844
    private static let channelChangeThreshold = 16

    private static func verifyReaderSettings(_ story: String, plain: String) throws {
        let suite = "pine-test-" + UUID().uuidString
        let store = UserDefaults(suiteName: suite)!
        defer { store.removePersistentDomain(forName: suite) }
        guard let botchan = Bundle.main.url(forResource: "botchan", withExtension: "xhtml"),
              let chapter = try? String(contentsOf: botchan, encoding: .utf8),
              chapter.components(separatedBy: "<ruby>").count == 267,
              chapter.replacingOccurrences(of: "<rt>.*?</rt>|<[^>]+>|[\\r\\n]", with: "", options: .regularExpression).count == 7521,
              ReaderOptions().isBotchan, !ReaderOptions(["copies": "1"]).isBotchan,
              ReaderOptions(["sample": "botchan", "copies": "1000"]).count == 1 else {
            throw GoldenError.message("long sample or saved sample selection invalid")
        }
        let custom = ReaderOptions([
            "font-family": "sans-serif", "font-weight": "700", "font-size": "19",
            "letter-spacing": "0.05", "text-align": "justify", "text-indent": "1",
            "line-break": "strict", "--pine-mixed-spacing": "0.25", "paragraphRows": "2",
            "--pine-ruby-scale": "0.625", "--pine-ruby-gap": "0.125",
            "panes": "2", "copies": "10", "speed": "120"
        ])
        custom.save(to: store)
        guard custom.pitch == 19 * 1.8125, ReaderOptions.restore(from: store) == custom,
              ReaderOptions(["font-size": "999", "unknown": "bad"]) == ReaderOptions() else {
            throw GoldenError.message("reader settings did not round-trip")
        }
        let reader = PineReader(frame: CGRect(x: 0, y: 0, width: 343, height: 672))
        let presets = ReaderOptions.catalog.presets
        for (index, preset) in presets.enumerated() {
            let selected = custom.replacingTypography(ReaderOptions(preset.values))
            selected.save(to: store)
            guard selected.presetIndex == index, selected.panes == 2, selected.count == 10,
                  selected.speed == 120, ReaderOptions.restore(from: store) == selected,
                  ReaderOptions.restore(custom: true, from: store) == custom else {
                throw GoldenError.message("preset overwrote custom settings")
            }
            try reader.configure(selected.source(story), selected, reset: true)
            guard let book = reader.book, book.length == 1000,
                  book.vertical == (preset.name != "Web記事") else {
                throw GoldenError.message("preset layout failed")
            }
        }
        for direction in ["horizontal-tb", "vertical-rl"] {
            let options = custom.changing("writing-mode", to: direction)
            try reader.configure(options.source(story), options, reset: true)
            guard let book = reader.book,
                  book.lines.contains(where: { $0.pieces.isEmpty }),
                  book.text(in: 0..<1000).replacingOccurrences(of: "\n", with: "") == plain,
                  !book.text(in: 0..<1000).contains("\n\n") else {
                throw GoldenError.message("paragraph spacing changed copied text")
            }
        }
    }

    private static func verifyReaderEdges(_ reader: PineReader, book: ReaderChapter) throws {
        let width = reader.bounds.width
        var right: CGFloat = 0
        reader.visible { row, rect in if row == 0 { right = rect.maxX } }
        guard right == width - 24 else { throw GoldenError.message("missing leading inset") }
        reader.seek(3.5 * book.pitch)
        guard reader.anchor == book.offset(3) else { throw GoldenError.message("reader anchor moved") }
        for x in [1, width - 1] {
            reader.select(at: CGPoint(x: x, y: 10), begin: true)
            guard reader.selection != nil else { throw GoldenError.message("unselectable edge column") }
            reader.clearSelection()
        }
        reader.seek(reader.limit)
        var left: CGFloat = 0
        reader.visible { row, rect in if row == book.totalLines - 1 { left = rect.minX } }
        guard abs(left - 24) < 0.01 else { throw GoldenError.message("missing trailing inset") }
        reader.seek(0)
    }

    private static func verifyPrefetch(_ reader: PineReader, book: ReaderChapter) throws {
        var visible = [Int]()
        reader.visible { row, _ in visible.append(row) }
        guard let first = visible.first, let last = visible.last else {
            throw GoldenError.message("prefetch has no visible rows")
        }
        let window = first..<(last + 1)
        let ahead = reader.prefetchRows(forward: true, visible: window)
        let behind = reader.prefetchRows(forward: false, visible: window)
        for rows in [ahead, behind] {
            guard Set(rows).count == rows.count,
                  rows.allSatisfy({ (0..<book.totalLines).contains($0) && !window.contains($0) }) else {
                throw GoldenError.message("prefetch outside chapter or inside visible range")
            }
        }
        if reader.paged {
            if reader.currentStop == 0 {
                guard ahead.first == last + 1, ahead.count == window.count, behind == Array(ahead.reversed()) else {
                    throw GoldenError.message("first page did not prepare the next group")
                }
            } else if reader.currentStop == reader.lastStop {
                guard !behind.isEmpty, ahead == Array(behind.reversed()), behind.first == first - 1 else {
                    throw GoldenError.message("last page did not prepare the previous group")
                }
            } else if ahead.first != last + 1 || behind.first != first - 1 {
                throw GoldenError.message("prefetch direction did not follow page turn")
            }
        } else {
            guard ahead == Array((last + 1)..<min(book.totalLines, last + 5)),
                  behind == Array((max(0, first - 4)..<first).reversed()) else {
                throw GoldenError.message("wrong scroll lookahead range")
            }
        }
    }

    private static func verifyReader() throws {
        guard let url = Bundle.main.url(forResource: "chapter", withExtension: "xhtml") else {
            throw GoldenError.message("missing reader chapter")
        }
        let story = try String(contentsOf: url, encoding: .utf8)
        let plain = story.replacingOccurrences(of: "<rt>.*?</rt>|<[^>]+>|[\\r\\n]", with: "", options: .regularExpression)
        let demo = PineNativeDemoViewController()
        demo.view.frame = CGRect(x: 0, y: 0, width: 391, height: 800)
        demo.view.layoutIfNeeded()
        let safe = demo.view.safeAreaLayoutGuide.layoutFrame
        guard let reader = demo.view.subviews.compactMap({ $0 as? PineReader }).first,
              reader.frame.minX == safe.minX, reader.frame.maxX == safe.maxX else {
            throw GoldenError.message("reader does not span safe area")
        }
        try verifyReaderSettings(story, plain: plain)
        var options = ReaderOptions()
        for direction in [0, 1] {
            for mode in [0, 1, 2] {
                options = ReaderOptions(["writing-mode": direction == 0 ? "horizontal-tb" : "vertical-rl",
                    "font-size": ["16", "20", "24"][mode], "line-height": ["1.5", "1.75", "2.0"][mode],
                    "copies": "1000", "panes": String(mode)])
                let before = reader.anchor
                try reader.configure(options.source(story), options, reset: false)
                guard let book = reader.book, book.length == 1000, book.totalLines == book.lines.count * 1000,
                      book.text(in: 0..<1000).replacingOccurrences(of: "\n", with: "") == plain,
                      book.text(in: 998..<1002) == String(plain.suffix(2)) + "\n" + String(plain.prefix(2)) else {
                    throw GoldenError.message("reader content differs at direction \(direction), mode \(mode), length \(reader.book?.length ?? 0)")
                }
                var rows: [Int] = []
                reader.visible { row, _ in rows.append(row) }
                guard rows.contains(book.row(at: before)), rows.count < 100 else {
                    throw GoldenError.message("reader lost position \(before), \(reader.anchor) in \(mode)")
                }
                guard reader.bounces == (mode == 0),
                      reader.alwaysBounceHorizontal == (mode == 0 && direction == 1),
                      reader.alwaysBounceVertical == (mode == 0 && direction == 0) else {
                    throw GoldenError.message("reader bounces on the wrong axis")
                }
                for stop in [0, reader.lastStop / 2, reader.lastStop] {
                    let preview = reader.preview(stop)
                    reader.jump(stop)
                    try verifyPrefetch(reader, book: book)
                    guard reader.currentStop == stop, reader.indicator == preview else {
                        throw GoldenError.message("reader slider preview differs from destination")
                    }
                }
                guard reader.distance == reader.limit else { throw GoldenError.message("reader slider missed end") }
                reader.seek(0)
                if reader.paged && reader.vertical {
                    var group = 0
                    reader.visible { row, _ in group = row + 1 }
                    for fraction in [0.4, 0.6] {
                        reader.seek(reader.bounds.width * fraction)
                        var visible = [Int]()
                        reader.visible { row, _ in visible.append(row) }
                        guard let first = visible.first, let last = visible.last, first > 0, last < group * 2 - 1 else {
                            throw GoldenError.message("expected partial pages")
                        }
                        let window = first..<(last + 1)
                        let ahead = reader.prefetchRows(forward: true, visible: window)
                        let behind = reader.prefetchRows(forward: false, visible: window)
                        guard Set((last + 1)..<(group * 2)).isSubset(of: ahead),
                              Set(0..<first).isSubset(of: behind) else {
                            throw GoldenError.message("partially visible page lost prefetched columns")
                        }
                    }
                    reader.seek(0)
                }
                if direction == 1 && mode == 0 {
                    try verifyReaderEdges(reader, book: book)
                }
                reader.select(at: CGPoint(x: direction == 0 ? 34 : reader.bounds.width - 34, y: 10), begin: true)
                guard let selected = reader.selectedText, !selected.isEmpty, plain.hasPrefix(selected),
                      !selected.contains("みお") else { throw GoldenError.message("reader selection mismatch") }
                reader.clearSelection()
                reader.seek(reader.limit)
                rows.removeAll()
                reader.visible { row, _ in rows.append(row) }
                guard rows.last == book.totalLines - 1 else { throw GoldenError.message("missing last line") }
                if mode == 0 { reader.seek(CGFloat(book.lines.count * 500 + 7) * options.pitch) }
                else { reader.seek(0) }
            }
        }
    }

    static func run(updateGoldens: Bool) {
        let outputDirectory = FileManager.default.urls(
            for: .documentDirectory,
            in: .userDomainMask
        )[0].appendingPathComponent("native-goldens", isDirectory: true)
        do {
            try FileManager.default.createDirectory(
                at: outputDirectory,
                withIntermediateDirectories: true
            )
            try verifyDiffAlgorithm()
            try verifyVerticalMarks()
            try verifyJapaneseGlyphs()
            try verifyStrictUtf8AndActionValidation()
            try verifyTouchActionsAndGenerationSafety()
            try verifyInteractiveAccessibilityActions()
            try verifyAccessibilityGeometrySynchronization()
            try verifyLazyAccessibilityContainer()
            try verifyScrollViewAccessibilityUsesVisibleViewport()
            try verifyVerticalScrollRange()
            try verifyReader()
            try verifyVerticalScrollRange(viewportSized: true)
            let runtime = UIDevice.current.systemVersion
            let fixtures = [
                ("horizontal", PineNativeRendererSample.sampleXhtmlFixture),
                ("vertical", PineNativeRendererSample.verticalXhtmlFixture),
            ]
            // 一方が合わなくても両方の画像を確かめられるよう、先にすべて保存する。
            var captures: [(String, UIImage)] = []
            for (name, fixture) in fixtures {
                let image = try capture(fixture, name: name)
                let output = outputDirectory.appendingPathComponent("ios-\(runtime)-\(name).png")
                guard let png = image.pngData() else {
                    throw GoldenError.message("\(name): PNG encoding failed")
                }
                try png.write(to: output, options: .atomic)
                captures.append((name, image))
            }
            var results: [[String: Any]] = []
            for (name, image) in captures {
                if updateGoldens {
                    results.append(["fixture": name, "updated": true])
                } else {
                    guard let expectedUrl = Bundle.main.url(
                        forResource: "ios-\(runtime)-\(name)",
                        withExtension: "png",
                        subdirectory: "NativeGoldens"
                    ), let expected = UIImage(contentsOfFile: expectedUrl.path) else {
                        throw GoldenError.message("\(name): bundled baseline is missing")
                    }
                    let diff = try compare(image, expected)
                    guard diff.passes else {
                        throw GoldenError.message(
                            "\(name): changedPixelRatio=\(diff.changedPixelRatio), " +
                                "meanAbsoluteChannelDifference=\(diff.meanAbsoluteChannelDifference)"
                        )
                    }
                    results.append([
                        "fixture": name,
                        "changedPixelRatio": diff.changedPixelRatio,
                        "meanAbsoluteChannelDifference": diff.meanAbsoluteChannelDifference,
                    ])
                }
            }
            try writeStatus(
                [
                    "status": "passed",
                    "runtime": ProcessInfo.processInfo.operatingSystemVersionString,
                    "results": results,
                ],
                to: outputDirectory
            )
        } catch {
            try? writeStatus(
                [
                    "status": "failed",
                    "runtime": ProcessInfo.processInfo.operatingSystemVersionString,
                    "message": String(describing: error),
                ],
                to: outputDirectory
            )
        }
    }

    static func compare(_ actual: UIImage, _ expected: UIImage) throws -> PineNativeGoldenDiffResult {
        guard actual.size.width == expected.size.width,
              actual.size.height == expected.size.height else {
            throw GoldenError.message(
                "golden dimensions differ: actual=\(actual.size), expected=\(expected.size)"
            )
        }
        let actualBytes = try rgbaBytes(actual)
        let expectedBytes = try rgbaBytes(expected)
        let pixelCount = width * height
        var changedPixels = 0
        var absoluteChannelDifference = 0
        for pixel in 0..<pixelCount {
            let offset = pixel * 4
            var maxDifference = 0
            for channel in 0..<3 {
                let difference = abs(Int(actualBytes[offset + channel]) - Int(expectedBytes[offset + channel]))
                maxDifference = max(maxDifference, difference)
                absoluteChannelDifference += difference
            }
            if maxDifference > channelChangeThreshold {
                changedPixels += 1
            }
        }
        return PineNativeGoldenDiffResult(
            changedPixelRatio: Double(changedPixels) / Double(pixelCount),
            meanAbsoluteChannelDifference: Double(absoluteChannelDifference) / Double(pixelCount * 3)
        )
    }

    private static func verifyStrictUtf8AndActionValidation() throws {
        let expected = "https://例.example/😀\0x"
        let bytes = Array(expected.utf8)
        let decoded = try bytes.withUnsafeBufferPointer { buffer in
            try strictString(
                from: buffer.baseAddress,
                bufferLength: buffer.count,
                offset: 0,
                length: buffer.count
            )
        }
        guard decoded == expected else {
            throw GoldenError.message("strict UTF-8 decoder changed valid content")
        }

        let invalidInputs: [[UInt8]] = [
            [0xC0, 0xAF],
            [0x80],
            [0xF0, 0x9F, 0x98],
            [0xED, 0xA0, 0x80],
            [0xF4, 0x90, 0x80, 0x80],
        ]
        for invalid in invalidInputs {
            do {
                _ = try invalid.withUnsafeBufferPointer { buffer in
                    try strictString(
                        from: buffer.baseAddress,
                        bufferLength: buffer.count,
                        offset: 0,
                        length: buffer.count
                    )
                }
                throw GoldenError.message("strict UTF-8 decoder accepted malformed input")
            } catch let error as GoldenError {
                throw error
            } catch {
                // The strict decoder must reject malformed bytes instead of replacing them.
            }
        }

        let valid = PineNativeCopiedActionRecord(
            actionId: 7,
            actionKind: UInt32(PINE_ACTION_LINK),
            actionOffset: 0,
            actionLength: bytes.count,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            semantic: .hit(UInt32(PINE_HIT_KIND_LINK)),
            storage: .hitRegions
        )
        let malformedRecords = [
            PineNativeCopiedActionRecord(copying: valid, actionKind: 99),
            PineNativeCopiedActionRecord(copying: valid, actionId: 0),
            PineNativeCopiedActionRecord(copying: valid, actionOffset: Int.max),
            PineNativeCopiedActionRecord(copying: valid, actionLength: 0),
        ]
        for malformed in malformedRecords {
            do {
                _ = try validateCopiedActionRecords(
                    [valid, malformed],
                    hitActionBuffer: bytes,
                    accessibilityActionBuffer: []
                )
                throw GoldenError.message("malformed action record published a partial cache")
            } catch let error as GoldenError {
                throw error
            } catch {
                // Whole-layout validation is expected to fail before cache publication.
            }
        }
        let inconsistentMetadata = PineNativeCopiedActionRecord(
            copying: valid,
            sectionId: 2,
            semantic: .accessibility(UInt32(PINE_ACCESSIBILITY_ROLE_LINK)),
            storage: .accessibility
        )
        do {
            _ = try validateCopiedActionRecords(
                [valid, inconsistentMetadata],
                hitActionBuffer: bytes,
                accessibilityActionBuffer: bytes
            )
            throw GoldenError.message("inconsistent action metadata was accepted")
        } catch let error as GoldenError {
            throw error
        } catch {
            // Same-ID metadata must agree across record families.
        }

        let action = PineNativeAction(
            sourceGeneration: 1,
            documentVersion: 1,
            actionId: 7,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: expected)
        )
        guard action.actionId == 7, action.kind == .link(target: expected) else {
            throw GoldenError.message("native action value changed after construction")
        }

        let semantics: [PineNativeActionSemantic] = [
            .accessibility(UInt32(PINE_ACCESSIBILITY_ROLE_TEXT)),
            .accessibility(UInt32(PINE_ACCESSIBILITY_ROLE_IMAGE)),
            .accessibility(UInt32(PINE_ACCESSIBILITY_ROLE_LINK)),
            .accessibility(UInt32(PINE_ACCESSIBILITY_ROLE_NOTE)),
        ]
        for actionKind in [UInt32(PINE_ACTION_NONE), UInt32(PINE_ACTION_LINK), UInt32(PINE_ACTION_NOTE)] {
            for (semanticIndex, semantic) in semantics.enumerated() {
                let interactive = actionKind != UInt32(PINE_ACTION_NONE)
                let candidate = PineNativeCopiedActionRecord(
                    actionId: interactive ? 1 : 0,
                    actionKind: actionKind,
                    actionOffset: 0,
                    actionLength: interactive ? bytes.count : 0,
                    sectionId: 1,
                    sourceStart: 0,
                    sourceEnd: 1,
                    semantic: semantic,
                    storage: .accessibility
                )
                let expectedResult = (actionKind == UInt32(PINE_ACTION_NONE) && semanticIndex < 2)
                    || (actionKind == UInt32(PINE_ACTION_LINK) && semanticIndex == 2)
                    || (actionKind == UInt32(PINE_ACTION_NOTE) && semanticIndex == 3)
                let accepted: Bool
                do {
                    _ = try validateCopiedActionRecords(
                        [candidate],
                        hitActionBuffer: [],
                        accessibilityActionBuffer: bytes
                    )
                    accepted = true
                } catch {
                    accepted = false
                }
                guard accepted == expectedResult else {
                    throw GoldenError.message("action semantic matrix validation differed")
                }
            }
        }

        guard validateNativePointerLength(nil, length: 0),
              !validateNativePointerLength(nil, length: 1),
              !validateNativeRecordSpan(PineNativeRecordSpan(offset: 4, length: 2, total: 5)) else {
            throw GoldenError.message("native pointer or out-of-range span validation differed")
        }
        let validSpans = PineNativeChunkPayloadSpans.allFamilies(
            PineNativeRecordSpan(offset: 0, length: 1, total: 1)
        )
        for family in PineNativePayloadFamily.allCases {
            var malformed = validSpans
            malformed[family] = PineNativeRecordSpan(offset: Int.max, length: 1, total: 1)
            do {
                try validateNativeChunkPayloadSpans(malformed)
                throw GoldenError.message("malformed \(family) payload span was accepted")
            } catch let error as GoldenError {
                throw error
            } catch {
                // Every malformed family must fail before layout cache publication.
            }
        }
    }

    private static func verifyTouchActionsAndGenerationSafety() throws {
        let local = CGPoint(x: 7, y: 11)
        let origin = CGPoint(x: 100, y: 200)
        guard pineNativeDocumentPoint(
            from: local,
            viewportOrigin: origin,
            mode: .documentChild
        ) == local,
        pineNativeDocumentPoint(
            from: local,
            viewportOrigin: origin,
            mode: .viewportTranslated
        ) == CGPoint(x: 107, y: 211) else {
            throw GoldenError.message("content coordinate conversion changed")
        }

        var checked = PineCheckedGeneration(value: UInt64.max - 1)
        guard checked.advance() == UInt64.max,
              checked.advance() == nil,
              checked.isExhausted,
              checked.advance() == nil,
              checked.value == UInt64.max else {
            throw GoldenError.message("checked generation wrapped or reused a token")
        }

        let actions: [UInt64: PineNativeValidatedAction] = [
            1: PineNativeValidatedAction(
                sectionId: 1,
                sourceStart: 0,
                sourceEnd: 4,
                kind: .link(target: "https://example.com/large")
            ),
            2: PineNativeValidatedAction(
                sectionId: 1,
                sourceStart: 5,
                sourceEnd: 9,
                kind: .note(id: "small-later")
            ),
            3: PineNativeValidatedAction(
                sectionId: 1,
                sourceStart: 10,
                sourceEnd: 14,
                kind: .link(target: "https://example.com/small-first")
            ),
        ]
        let records = [
            PineNativeHitTestRecord(
                aggregateIndex: 0, kind: UInt32(PINE_HIT_KIND_TEXT), sectionId: 1,
                sourceStart: 0, sourceEnd: 4, rect: CGRect(x: 0, y: 0, width: 1, height: 1),
                actionId: 0, actionKind: UInt32(PINE_ACTION_NONE)
            ),
            PineNativeHitTestRecord(
                aggregateIndex: 1, kind: UInt32(PINE_HIT_KIND_IMAGE), sectionId: 1,
                sourceStart: 0, sourceEnd: 4, rect: CGRect(x: 0, y: 0, width: 1, height: 1),
                actionId: 0, actionKind: UInt32(PINE_ACTION_NONE)
            ),
            PineNativeHitTestRecord(
                aggregateIndex: 2, kind: UInt32(PINE_HIT_KIND_LINK), sectionId: 99,
                sourceStart: 10, sourceEnd: 14, rect: CGRect(x: 0, y: 0, width: 1, height: 1),
                actionId: 3, actionKind: UInt32(PINE_ACTION_LINK)
            ),
            PineNativeHitTestRecord(
                aggregateIndex: 5, kind: UInt32(PINE_HIT_KIND_LINK), sectionId: 1,
                sourceStart: 0, sourceEnd: 4, rect: CGRect(x: 0, y: 0, width: 20, height: 20),
                actionId: 1, actionKind: UInt32(PINE_ACTION_LINK)
            ),
            PineNativeHitTestRecord(
                aggregateIndex: 4, kind: UInt32(PINE_HIT_KIND_NOTE), sectionId: 1,
                sourceStart: 5, sourceEnd: 9, rect: CGRect(x: 0, y: 0, width: 10, height: 10),
                actionId: 2, actionKind: UInt32(PINE_ACTION_NOTE)
            ),
            PineNativeHitTestRecord(
                aggregateIndex: 3, kind: UInt32(PINE_HIT_KIND_LINK), sectionId: 1,
                sourceStart: 10, sourceEnd: 14, rect: CGRect(x: 0, y: 0, width: 10, height: 10),
                actionId: 3, actionKind: UInt32(PINE_ACTION_LINK)
            ),
        ]
        guard let selected = selectPineNativeActionCandidate(
            at: CGPoint(x: 0.5, y: 0.5), records: records, actions: actions
        ), selected.aggregateIndex == 3,
        selected.action.kind == .link(target: "https://example.com/small-first") else {
            throw GoldenError.message("action candidate ordering changed")
        }
        let unsafeRects = [
            CGRect(x: 0, y: 0, width: 0, height: 1),
            CGRect(x: 0, y: 0, width: -1, height: 1),
            CGRect(x: 0, y: 0, width: CGFloat.nan, height: 1),
            CGRect(x: 0, y: 0, width: CGFloat.infinity, height: 1),
            CGRect(x: 0, y: 0, width: CGFloat.greatestFiniteMagnitude, height: 2),
            CGRect(
                x: 0,
                y: 0,
                width: CGFloat.leastNonzeroMagnitude,
                height: CGFloat.leastNonzeroMagnitude
            ),
        ]
        let unsafeRecords = unsafeRects.enumerated().map { index, rect in
            PineNativeHitTestRecord(
                aggregateIndex: index,
                kind: UInt32(PINE_HIT_KIND_LINK),
                sectionId: 1,
                sourceStart: 0,
                sourceEnd: 4,
                rect: rect,
                actionId: 1,
                actionKind: UInt32(PINE_ACTION_LINK)
            )
        }
        for record in unsafeRecords {
            guard selectPineNativeActionCandidate(
                at: .zero,
                records: [record],
                actions: actions
            ) == nil else {
                throw GoldenError.message("unsafe action rectangle was accepted")
            }
        }
        let validSafetyRecord = PineNativeHitTestRecord(
            aggregateIndex: 100,
            kind: UInt32(PINE_HIT_KIND_LINK),
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            rect: CGRect(x: -1, y: -1, width: 2, height: 2),
            actionId: 1,
            actionKind: UInt32(PINE_ACTION_LINK)
        )
        guard selectPineNativeActionCandidate(
            at: .zero,
            records: unsafeRecords + [validSafetyRecord],
            actions: actions
        )?.aggregateIndex == 100 else {
            throw GoldenError.message("unsafe action rectangle outranked a valid candidate")
        }

        let view = PineNativeTextView(frame: CGRect(x: 0, y: 0, width: width, height: height))
        view.accessibilityNotificationObserver = { _, _ in }
        let tapRecognizers = view.gestureRecognizers?.compactMap { $0 as? UITapGestureRecognizer } ?? []
        guard tapRecognizers.count == 1, tapRecognizers[0].cancelsTouchesInView == false else {
            throw GoldenError.message("tap recognizer blocks or duplicates touch handling")
        }
        try verifyGestureSelectorPath()
        try verifyLayoutInvalidationRejectsOldActions()
        try view.setXhtml("<p><a href=\"https://example.com/old\">old</a></p>")
        let sourceGeneration = view.sourceGenerationValue
        let layoutGeneration = view.layoutGenerationValue
        let action = PineNativeAction(
            sourceGeneration: sourceGeneration,
            documentVersion: 1,
            actionId: 7,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 3,
            kind: .link(target: "https://example.com/old")
        )
        var queryCount = 0
        var callbackCount = 0
        view.actionQuery = { _, _ in
            queryCount += 1
            return PineNativeResolvedAction(action: action, layoutGeneration: layoutGeneration)
        }
        guard view.dispatchAction(at: .zero, coordinateMode: .documentChild) == false else {
            throw GoldenError.message("dispatch without callback succeeded")
        }
        view.onAction = { _ in false }
        guard view.dispatchAction(at: .zero, coordinateMode: .documentChild) == false else {
            throw GoldenError.message("false callback result was ignored")
        }
        view.onAction = { received in
            callbackCount += 1
            guard received == action else { return false }
            try? view.setPlainText("replacement")
            return true
        }
        guard view.dispatchAction(at: .zero, coordinateMode: .documentChild),
              callbackCount == 1,
              queryCount == 2,
              view.dispatchAction(at: .zero, coordinateMode: .documentChild) == false,
              callbackCount == 1 else {
            throw GoldenError.message("callback dispatch or reentrant invalidation changed")
        }

        let sourceAfterReplacement = view.sourceGenerationValue
        let layoutAfterReplacement = view.layoutGenerationValue
        view.visibleViewportSize = CGSize(width: width - 10, height: height)
        try view.relayout()
        guard view.sourceGenerationValue == sourceAfterReplacement,
              view.layoutGenerationValue > layoutAfterReplacement else {
            throw GoldenError.message("viewport relayout changed the wrong generation")
        }
        let layoutAfterViewport = view.layoutGenerationValue
        try view.setXhtml("<p>changed source</p>")
        guard view.sourceGenerationValue > sourceAfterReplacement,
              view.layoutGenerationValue > layoutAfterViewport else {
            throw GoldenError.message("source mutation did not advance both generations")
        }

        let staleLayoutAction = PineNativeAction(
            sourceGeneration: view.sourceGenerationValue,
            documentVersion: 2,
            actionId: 8,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 3,
            kind: .note(id: "stale-layout")
        )
        view.actionQuery = { _, _ in
            PineNativeResolvedAction(
                action: staleLayoutAction,
                layoutGeneration: layoutAfterViewport
            )
        }
        view.onAction = { _ in
            callbackCount += 1
            return true
        }
        guard view.dispatchAction(at: .zero, coordinateMode: .documentChild) == false,
              callbackCount == 1 else {
            throw GoldenError.message("stale layout generation reached callback")
        }

        let viewportView = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 240, height: 120)
        )
        viewportView.accessibilityNotificationObserver = { _, _ in }
        let linkedBody = (0..<48).map {
            "<p><a href=\"https://example.com/\($0)\">linked paragraph \($0)</a></p>"
        }.joined()
        try viewportView.setXhtml("<html><body>\(linkedBody)</body></html>")
        let firstViewportAction = firstAction(
            in: viewportView,
            coordinateMode: .viewportTranslated
        )
        viewportView.viewportOrigin = CGPoint(
            x: 0,
            y: max(viewportView.contentHeight - viewportView.bounds.height, 0)
        )
        let lastViewportAction = firstAction(
            in: viewportView,
            coordinateMode: .viewportTranslated
        )
        guard firstViewportAction != nil,
              lastViewportAction != nil,
              firstViewportAction?.kind != lastViewportAction?.kind else {
            throw GoldenError.message("tap query did not use the updated viewport before redraw")
        }

        let exhausted = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height),
            sourceGeneration: PineCheckedGeneration(value: UInt64.max - 1),
            layoutGeneration: PineCheckedGeneration(value: UInt64.max - 1)
        )
        exhausted.accessibilityNotificationObserver = { _, _ in }
        try exhausted.setPlainText("last token")
        guard exhausted.sourceGenerationValue == UInt64.max,
              exhausted.layoutGenerationValue == UInt64.max else {
            throw GoldenError.message("last fresh generation was not issued")
        }
        let lastSourceAction = PineNativeAction(
            sourceGeneration: UInt64.max,
            documentVersion: 1,
            actionId: 1,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: "https://example.com/last-source")
        )
        var sourceQueryCount = 0
        var sourceCallbackCount = 0
        exhausted.actionQuery = { _, _ in
            sourceQueryCount += 1
            return PineNativeResolvedAction(
                action: lastSourceAction,
                layoutGeneration: UInt64.max
            )
        }
        exhausted.onAction = { received in
            sourceCallbackCount += 1
            return received == lastSourceAction
        }
        guard exhausted.dispatchAction(at: .zero, coordinateMode: .documentChild),
              sourceQueryCount == 1,
              sourceCallbackCount == 1 else {
            throw GoldenError.message("last fresh source generation did not dispatch")
        }
        try exhausted.setPlainText("overflow")
        guard exhausted.sourceGenerationIsExhausted,
              exhausted.hasNativeLayout == false,
              exhausted.dispatchAction(at: .zero, coordinateMode: .documentChild) == false,
              exhausted.dispatchAction(at: .zero, coordinateMode: .documentChild) == false,
              sourceQueryCount == 1,
              sourceCallbackCount == 1 else {
            throw GoldenError.message("generation exhaustion retained action state")
        }

        let layoutExhausted = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height),
            sourceGeneration: PineCheckedGeneration(),
            layoutGeneration: PineCheckedGeneration(value: UInt64.max - 1)
        )
        layoutExhausted.accessibilityNotificationObserver = { _, _ in }
        try layoutExhausted.setPlainText("last layout token")
        guard layoutExhausted.layoutGenerationValue == UInt64.max else {
            throw GoldenError.message("last fresh layout generation was not issued")
        }
        let lastLayoutAction = PineNativeAction(
            sourceGeneration: layoutExhausted.sourceGenerationValue,
            documentVersion: 1,
            actionId: 2,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .note(id: "last-layout")
        )
        var layoutQueryCount = 0
        var layoutCallbackCount = 0
        layoutExhausted.actionQuery = { _, _ in
            layoutQueryCount += 1
            return PineNativeResolvedAction(
                action: lastLayoutAction,
                layoutGeneration: UInt64.max
            )
        }
        layoutExhausted.onAction = { received in
            layoutCallbackCount += 1
            return received == lastLayoutAction
        }
        guard layoutExhausted.dispatchAction(at: .zero, coordinateMode: .documentChild),
              layoutQueryCount == 1,
              layoutCallbackCount == 1 else {
            throw GoldenError.message("last fresh layout generation did not dispatch")
        }
        layoutExhausted.visibleViewportSize = CGSize(width: width - 10, height: height)
        try layoutExhausted.relayout()
        guard layoutExhausted.layoutGenerationIsExhausted,
              layoutExhausted.hasNativeLayout == false,
              layoutExhausted.dispatchAction(
                  at: .zero,
                  coordinateMode: .documentChild
              ) == false,
              layoutExhausted.dispatchAction(
                  at: .zero,
                  coordinateMode: .documentChild
              ) == false,
              layoutQueryCount == 1,
              layoutCallbackCount == 1 else {
            throw GoldenError.message("layout generation exhaustion retained action state")
        }
    }

    private static func verifyGestureSelectorPath() throws {
        let standalone = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 240, height: 120)
        )
        standalone.accessibilityNotificationObserver = { _, _ in }
        try standalone.setPlainText("standalone")
        standalone.viewportOrigin = CGPoint(x: 50, y: 70)
        let standaloneAction = PineNativeAction(
            sourceGeneration: standalone.sourceGenerationValue,
            documentVersion: 1,
            actionId: 40,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: "https://example.com/standalone")
        )
        var standalonePoint: CGPoint?
        var standaloneQueryCount = 0
        var standaloneCallbackCount = 0
        standalone.actionQuery = { point, _ in
            standalonePoint = point
            standaloneQueryCount += 1
            return PineNativeResolvedAction(
                action: standaloneAction,
                layoutGeneration: standalone.layoutGenerationValue
            )
        }
        standalone.onAction = { received in
            standaloneCallbackCount += 1
            return received == standaloneAction
        }
        let localPoint = CGPoint(x: 7, y: 11)
        invokeTapSelector(on: standalone, state: .possible, location: localPoint)
        guard standaloneQueryCount == 0, standaloneCallbackCount == 0 else {
            throw GoldenError.message("non-ended gesture dispatched an action")
        }
        invokeTapSelector(on: standalone, state: .ended, location: localPoint)
        guard standaloneQueryCount == 1,
              standaloneCallbackCount == 1,
              standalonePoint == CGPoint(x: 57, y: 81) else {
            throw GoldenError.message("standalone gesture did not translate viewport origin once")
        }

        let scrollView = PineNativeScrollView(
            frame: CGRect(x: 0, y: 0, width: 240, height: 120)
        )
        scrollView.textView.accessibilityNotificationObserver = { _, _ in }
        try scrollView.setPlainText("document child")
        scrollView.textView.viewportOrigin = CGPoint(x: 50, y: 70)
        let child = scrollView.textView
        let childAction = PineNativeAction(
            sourceGeneration: child.sourceGenerationValue,
            documentVersion: 1,
            actionId: 41,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .note(id: "document-child")
        )
        var childPoint: CGPoint?
        var childQueryCount = 0
        var childCallbackCount = 0
        child.actionQuery = { point, _ in
            childPoint = point
            childQueryCount += 1
            return PineNativeResolvedAction(
                action: childAction,
                layoutGeneration: child.layoutGenerationValue
            )
        }
        child.onAction = { received in
            childCallbackCount += 1
            return received == childAction
        }
        invokeTapSelector(on: child, state: .ended, location: localPoint)
        guard child.superview === scrollView,
              child.appliesViewportTranslation == false,
              childQueryCount == 1,
              childCallbackCount == 1,
              childPoint == localPoint else {
            throw GoldenError.message("document-child gesture changed local coordinates")
        }
    }

    private static func verifyLayoutInvalidationRejectsOldActions() throws {
        let failing = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 240, height: 120)
        )
        failing.accessibilityNotificationObserver = { _, _ in }
        try failing.setXhtml("<p><a href=\"https://example.com/old\">old</a></p>")
        let failedLayoutGeneration = failing.layoutGenerationValue
        let failedAction = PineNativeAction(
            sourceGeneration: failing.sourceGenerationValue,
            documentVersion: 1,
            actionId: 50,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: "https://example.com/old")
        )
        var failedQueryCount = 0
        var failedCallbackCount = 0
        failing.actionQuery = { _, _ in
            failedQueryCount += 1
            return PineNativeResolvedAction(
                action: failedAction,
                layoutGeneration: failedLayoutGeneration
            )
        }
        failing.onAction = { received in
            failedCallbackCount += 1
            return received == failedAction
        }
        guard failing.dispatchAction(at: .zero, coordinateMode: .documentChild) else {
            throw GoldenError.message("valid action did not dispatch before layout failure")
        }
        var layoutFailed = false
        do {
            try failing.setXhtml("<html><body><p>broken</body></html>")
        } catch {
            layoutFailed = true
        }
        guard layoutFailed,
              failing.layoutGenerationValue != failedLayoutGeneration,
              failing.hasNativeLayout == false,
              failing.dispatchAction(at: .zero, coordinateMode: .documentChild) == false,
              failedQueryCount == 2,
              failedCallbackCount == 1 else {
            throw GoldenError.message("layout failure retained an old action")
        }

        let empty = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 240, height: 120)
        )
        empty.accessibilityNotificationObserver = { _, _ in }
        try empty.setPlainText("old")
        let emptyLayoutGeneration = empty.layoutGenerationValue
        let emptyAction = PineNativeAction(
            sourceGeneration: empty.sourceGenerationValue,
            documentVersion: 1,
            actionId: 51,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 3,
            kind: .note(id: "old-empty")
        )
        var emptyQueryCount = 0
        var emptyCallbackCount = 0
        empty.actionQuery = { _, _ in
            emptyQueryCount += 1
            return PineNativeResolvedAction(
                action: emptyAction,
                layoutGeneration: emptyLayoutGeneration
            )
        }
        empty.onAction = { received in
            emptyCallbackCount += 1
            return received == emptyAction
        }
        guard empty.dispatchAction(at: .zero, coordinateMode: .documentChild) else {
            throw GoldenError.message("valid action did not dispatch before empty layout")
        }
        try empty.setPlainText("")
        guard empty.layoutGenerationValue != emptyLayoutGeneration,
              empty.hasNativeLayout == false,
              empty.dispatchAction(at: .zero, coordinateMode: .documentChild) == false,
              emptyQueryCount == 2,
              emptyCallbackCount == 1 else {
            throw GoldenError.message("empty layout retained an old action")
        }
    }

    private static func invokeTapSelector(
        on view: PineNativeTextView,
        state: UIGestureRecognizer.State,
        location: CGPoint
    ) {
        let recognizer = PineGoldenTapGestureRecognizer(state: state, location: location)
        _ = view.perform(
            #selector(PineNativeTextView.handleTap(_:)),
            with: recognizer
        )
    }

    private static func firstAction(
        in view: PineNativeTextView,
        coordinateMode: PineNativeContentCoordinateMode
    ) -> PineNativeAction? {
        var found: PineNativeAction?
        view.onAction = { action in
            found = action
            return true
        }
        for y in stride(from: CGFloat(1), to: view.bounds.height, by: 4) {
            for x in [CGFloat(1), 20, 60, 120] {
                if view.dispatchAction(
                    at: CGPoint(x: x, y: y),
                    coordinateMode: coordinateMode
                ) {
                    return found
                }
            }
        }
        return nil
    }

    private static func capture(_ fixture: String, name: String) throws -> UIImage {
        try verifyStableAccessibilityExtraction(fixture, name: name)
        let view = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height)
        )
        view.backgroundColor = .white
        try view.setXhtml(fixture)
        view.layoutIfNeeded()
        guard view.accessibilityExtractionAttemptCount == 0 else {
            throw GoldenError.message("\(name): layout eagerly extracted accessibility items")
        }
        let accessibilityItems = view.nativeAccessibilityItems
        guard view.accessibilityExtractionAttemptCount == 1,
              !accessibilityItems.isEmpty,
              accessibilityItems.allSatisfy({ !$0.label.isEmpty }),
              view.accessibilityElementCount() == accessibilityItems.count else {
            throw GoldenError.message("\(name): native accessibility elements are incomplete")
        }
        if name == "horizontal" {
            guard accessibilityItems.contains(where: { $0.role == 3 && $0.label == "挿絵" }),
                  accessibilityItems.contains(where: { $0.role == 4 && $0.label == "*" }) else {
                let items = accessibilityItems
                    .map { "\($0.role):\($0.label)" }
                    .joined(separator: ",")
                throw GoldenError.message(
                    "horizontal: image or note accessibility item is missing; items=\(items)"
                )
            }
        } else if name == "vertical" {
            guard accessibilityItems.contains(where: { $0.label == "12" && $0.height > 0 }) else {
                throw GoldenError.message("vertical: tate-chu-yoko accessibility item is missing")
            }
        }

        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(
            size: CGSize(width: width, height: height),
            format: format
        ).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(x: 0, y: 0, width: width, height: height))
            view.layer.render(in: context.cgContext)
        }
    }

    private static func verifyStableAccessibilityExtraction(
        _ fixture: String,
        name: String
    ) throws {
        let renderer = PineNativeRendererSample()
        try renderer.layoutXhtml(
            fixture,
            viewportWidth: Float(width),
            viewportHeight: Float(height)
        )
        guard renderer.visibleAccessibilityQueryCount == 0 else {
            throw GoldenError.message("\(name): accessibility query count did not start at zero")
        }
        let first = try renderer.visibleAccessibilityItems(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: Float(width),
            viewportHeight: Float(height)
        )
        guard renderer.visibleAccessibilityQueryCount == 1 else {
            throw GoldenError.message("\(name): first accessibility extraction was not counted once")
        }
        let repeated = try renderer.visibleAccessibilityItems(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: Float(width),
            viewportHeight: Float(height)
        )
        let recordIndices = first.map(\.recordIndex)
        guard renderer.visibleAccessibilityQueryCount == 2,
              recordIndices == repeated.map(\.recordIndex),
              Set(recordIndices).count == first.count else {
            throw GoldenError.message("\(name): accessibility record identity is unstable")
        }
    }

    private static func verifyLazyAccessibilityContainer() throws {
        let view = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height)
        )
        var layoutNotificationCount = 0
        view.accessibilityNotificationObserver = { notification, _ in
            if notification == .layoutChanged {
                layoutNotificationCount += 1
            }
        }
        try view.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        let notificationsAfterInitialLayout = layoutNotificationCount
        let layoutAttemptsAfterInitialLayout = view.nativeLayoutAttemptCount
        view.layoutSubviews()
        view.setNeedsLayout()
        view.layoutIfNeeded()
        guard layoutNotificationCount == notificationsAfterInitialLayout,
              view.nativeLayoutAttemptCount == layoutAttemptsAfterInitialLayout,
              view.accessibilityExtractionAttemptCount == 0 else {
            throw GoldenError.message("unchanged layout repeated layout, notification, or extraction")
        }
        try view.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        guard layoutNotificationCount == notificationsAfterInitialLayout,
              view.nativeLayoutAttemptCount == layoutAttemptsAfterInitialLayout else {
            throw GoldenError.message("unchanged source repeated layout or notification")
        }
        UIGraphicsBeginImageContextWithOptions(view.bounds.size, true, 1)
        view.draw(view.bounds)
        UIGraphicsEndImageContext()
        guard view.accessibilityExtractionAttemptCount == 0 else {
            throw GoldenError.message("layout or draw extracted accessibility items")
        }

        let items = view.nativeAccessibilityItems
        guard view.accessibilityExtractionAttemptCount == 1, !items.isEmpty else {
            throw GoldenError.message("accessor-first accessibility query did not extract once")
        }
        let count = view.accessibilityElementCount()
        guard count == items.count,
              let first = view.accessibilityElement(at: 0) as? UIAccessibilityElement,
              view.index(ofAccessibilityElement: first) == 0,
              view.accessibilityElement(at: 0) as AnyObject === first,
              view.accessibilityElement(at: -1) == nil,
              view.accessibilityElement(at: count) == nil,
              view.index(
                  ofAccessibilityElement: UIAccessibilityElement(accessibilityContainer: view)
              ) == NSNotFound,
              view.accessibilityExtractionAttemptCount == 1 else {
            throw GoldenError.message("clean accessibility container query contract failed")
        }

        view.viewportOrigin = CGPoint(x: 0, y: 1)
        guard view.accessibilityExtractionAttemptCount == 1,
              view.index(ofAccessibilityElement: first) == NSNotFound,
              view.accessibilityExtractionAttemptCount == 2,
              let replacement = view.accessibilityElement(at: 0) as? UIAccessibilityElement,
              replacement !== first else {
            throw GoldenError.message("viewport invalidation retained a stale accessibility element")
        }

        let notificationsBeforeEmpty = layoutNotificationCount
        try view.setXhtml("")
        let attemptsBeforeEmptyQuery = view.accessibilityExtractionAttemptCount
        guard view.accessibilityElementCount() == 0,
              view.accessibilityExtractionAttemptCount == attemptsBeforeEmptyQuery,
              layoutNotificationCount == notificationsBeforeEmpty + 1 else {
            throw GoldenError.message("empty source accessibility cache was stale")
        }
        view.layoutSubviews()
        view.setNeedsLayout()
        view.layoutIfNeeded()
        guard layoutNotificationCount == notificationsBeforeEmpty + 1 else {
            throw GoldenError.message("unchanged empty source repeated layout notification")
        }

        try view.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        guard view.accessibilityElementCount() > 0 else {
            throw GoldenError.message("valid accessibility cache did not recover after empty source")
        }
        let attemptsBeforeZeroBounds = view.accessibilityExtractionAttemptCount
        let notificationsBeforeZeroBounds = layoutNotificationCount
        view.bounds = .zero
        try view.relayout()
        guard view.accessibilityElementCount() == 0,
              view.accessibilityExtractionAttemptCount == attemptsBeforeZeroBounds,
              layoutNotificationCount == notificationsBeforeZeroBounds + 1 else {
            throw GoldenError.message("zero bounds attempted accessibility extraction")
        }
        try view.relayout()
        view.layoutSubviews()
        guard layoutNotificationCount == notificationsBeforeZeroBounds + 1 else {
            throw GoldenError.message("unchanged zero bounds repeated layout notification")
        }

        view.bounds = CGRect(x: 0, y: 0, width: width, height: height)
        try view.relayout()
        guard view.accessibilityElementCount() > 0 else {
            throw GoldenError.message("accessibility cache did not recover after zero bounds")
        }
        let attemptsBeforeLayoutFailure = view.accessibilityExtractionAttemptCount
        let layoutAttemptsBeforeFailure = view.nativeLayoutAttemptCount
        let notificationsBeforeFailure = layoutNotificationCount
        var layoutFailed = false
        do {
            try view.setXhtml("<html><body><p>broken</body></html>")
        } catch {
            layoutFailed = true
        }
        guard layoutFailed,
              view.nativeLayoutAttemptCount == layoutAttemptsBeforeFailure + 1,
              layoutNotificationCount == notificationsBeforeFailure + 1,
              view.accessibilityExtractionAttemptCount == attemptsBeforeLayoutFailure,
              view.accessibilityElementCount() == 0,
              view.accessibilityExtractionAttemptCount == attemptsBeforeLayoutFailure else {
            throw GoldenError.message("failed layout retained stale accessibility state")
        }
        view.layoutSubviews()
        view.setNeedsLayout()
        view.layoutIfNeeded()
        guard view.nativeLayoutAttemptCount == layoutAttemptsBeforeFailure + 1,
              layoutNotificationCount == notificationsBeforeFailure + 1,
              view.accessibilityExtractionAttemptCount == attemptsBeforeLayoutFailure else {
            throw GoldenError.message("failed layout was retried by unchanged layout callbacks")
        }

        let failingView = makeAccessibilityTestView()
        failingView.accessibilityItemsExtractor = {
            throw GoldenError.message("injected extraction failure")
        }
        try failingView.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        guard failingView.nativeAccessibilityItems.isEmpty,
              failingView.accessibilityExtractionAttemptCount == 1,
              failingView.accessibilityElementCount() == 0,
              failingView.accessibilityExtractionAttemptCount == 1 else {
            throw GoldenError.message("extraction failure did not publish one empty clean cache")
        }
        failingView.viewportOrigin = CGPoint(x: 0, y: 1)
        guard failingView.accessibilityExtractionAttemptCount == 1,
              failingView.accessibilityElementCount() == 0,
              failingView.accessibilityExtractionAttemptCount == 2 else {
            throw GoldenError.message("extraction failure did not retry after invalidation")
        }

        let reentrantView = makeAccessibilityTestView()
        try reentrantView.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        let productionExtractor = reentrantView.accessibilityItemsExtractor
        var isInsideExtractor = false
        var reentrantCount: Int?
        reentrantView.accessibilityItemsExtractor = {
            if !isInsideExtractor {
                isInsideExtractor = true
                reentrantCount = reentrantView.accessibilityElementCount()
                isInsideExtractor = false
            }
            return try productionExtractor()
        }
        let extractedCount = reentrantView.accessibilityElementCount()
        guard reentrantCount == 0,
              extractedCount > 0,
              reentrantView.accessibilityExtractionAttemptCount == 1 else {
            throw GoldenError.message("reentrant accessibility extraction did not observe clean empty cache")
        }

        let notificationView = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height)
        )
        var notifications: [UIAccessibility.Notification] = []
        notificationView.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }
        try notificationView.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        guard notifications.contains(.layoutChanged),
              notificationView.accessibilityExtractionAttemptCount == 0 else {
            throw GoldenError.message("layout notification triggered accessibility extraction")
        }
    }

    private static func verifyInteractiveAccessibilityActions() throws {
        let fixture = """
        <html><body><p>本文<a href="https://example.com/text">リンク</a><a data-pine-noteref="note-7">※</a><img src="plain.png" width="24" height="24" alt="通常画像"/><a href="https://example.com/image"><img src="linked.png" width="24" height="24"/></a></p></body></html>
        """
        let view = makeAccessibilityTestView()
        var activationNotifications: [UIAccessibility.Notification] = []
        view.accessibilityNotificationObserver = { notification, _ in
            activationNotifications.append(notification)
        }
        try view.setXhtml(fixture)
        activationNotifications.removeAll()
        let elements = try accessibilityElements(in: view)
        let text = try accessibilityElement(labeled: "本文", in: elements)
        let link = try accessibilityElement(labeled: "リンク", in: elements)
        let note = try accessibilityElement(labeled: "*", in: elements)
        let image = try accessibilityElement(labeled: "通常画像", in: elements)
        let linkedImage = try accessibilityElement(
            labeled: "https://example.com/image",
            in: elements
        )
        guard link.accessibilityTraits == .link,
              note.accessibilityTraits == .button,
              linkedImage.accessibilityTraits == .link,
              type(of: text) === UIAccessibilityElement.self,
              type(of: image) === UIAccessibilityElement.self,
              type(of: link) !== UIAccessibilityElement.self,
              type(of: note) !== UIAccessibilityElement.self,
              type(of: linkedImage) !== UIAccessibilityElement.self else {
            throw GoldenError.message("interactive accessibility element types or traits are invalid")
        }

        var received: [PineNativeAction] = []
        view.onAction = { action in
            received.append(action)
            return true
        }
        guard !text.accessibilityActivate(),
              !image.accessibilityActivate(),
              link.accessibilityActivate(),
              note.accessibilityActivate(),
              linkedImage.accessibilityActivate(),
              received.count == 3,
              received[0].kind == .link(target: "https://example.com/text"),
              received[1].kind == .note(id: "note-7"),
              received[2].kind == .link(target: "https://example.com/image") else {
            throw GoldenError.message("interactive accessibility action dispatch failed")
        }
        var rejectedCallbackCount = 0
        view.onAction = { _ in
            rejectedCallbackCount += 1
            return false
        }
        guard !link.accessibilityActivate(),
              rejectedCallbackCount == 1,
              activationNotifications.isEmpty else {
            throw GoldenError.message("rejected accessibility action returned true")
        }
        view.onAction = nil
        guard !link.accessibilityActivate(),
              rejectedCallbackCount == 1,
              activationNotifications.isEmpty else {
            throw GoldenError.message("missing accessibility callback returned true")
        }

        let identityView = makeAccessibilityTestView()
        try identityView.setXhtml(
            "<html><body><p><a href=\"https://example.com/current\">Current</a></p></body></html>"
        )
        let identityCurrent = try accessibilityElement(
            labeled: "Current",
            in: try accessibilityElements(in: identityView)
        )
        guard let detached = identityView.makeDetachedAccessibilityActionElementForTesting(
            copying: identityCurrent
        ) else {
            throw GoldenError.message("detached accessibility action element was not created")
        }
        let identityCurrentIndex = identityView.index(ofAccessibilityElement: identityCurrent)
        guard identityCurrentIndex != NSNotFound,
              identityView.index(ofAccessibilityElement: detached) == NSNotFound else {
            throw GoldenError.message("accessibility identity index accepted a detached object")
        }
        var identityCallbackCount = 0
        identityView.onAction = { action in
            identityCallbackCount += 1
            return action.kind == .link(target: "https://example.com/current")
        }
        guard identityCurrent.accessibilityActivate(),
              identityCallbackCount == 1,
              !detached.accessibilityActivate(),
              identityCallbackCount == 1,
              identityCurrent.accessibilityActivate(),
              identityCallbackCount == 2 else {
            throw GoldenError.message("accessibility activation ignored cached object identity")
        }
        identityView.viewportOrigin = CGPoint(x: 0, y: 1)
        guard identityView.index(ofAccessibilityElement: identityCurrent) == NSNotFound,
              identityView.index(ofAccessibilityElement: detached) == NSNotFound else {
            throw GoldenError.message("accessibility identity index retained stale objects")
        }
        let identityReplacement = try accessibilityElement(
            labeled: "Current",
            in: try accessibilityElements(in: identityView)
        )
        guard identityView.index(ofAccessibilityElement: identityReplacement)
            == identityCurrentIndex else {
            throw GoldenError.message("accessibility identity index did not rebuild coherently")
        }

        let staleView = makeAccessibilityTestView()
        var staleCallbackCount = 0
        var notifications: [UIAccessibility.Notification] = []
        staleView.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }
        staleView.onAction = { _ in
            staleCallbackCount += 1
            return true
        }
        try staleView.setXhtml(
            "<html><body><p><a href=\"https://example.com/a\">A</a></p></body></html>"
        )
        notifications.removeAll()
        var current = try accessibilityElement(
            labeled: "A",
            in: try accessibilityElements(in: staleView)
        )
        staleView.viewportOrigin = CGPoint(x: 0, y: 1)
        guard !current.accessibilityActivate(), staleCallbackCount == 0, notifications.isEmpty else {
            throw GoldenError.message("viewport-origin invalidation accepted a stale action")
        }
        current = try accessibilityElement(labeled: "A", in: try accessibilityElements(in: staleView))
        guard current.accessibilityActivate(), staleCallbackCount == 1 else {
            throw GoldenError.message("current accessibility element did not activate")
        }
        staleCallbackCount = 0
        staleView.visibleViewportSize = CGSize(width: width - 10, height: height - 10)
        guard !current.accessibilityActivate(), staleCallbackCount == 0, notifications.isEmpty else {
            throw GoldenError.message("viewport-size invalidation accepted a stale action")
        }
        current = try accessibilityElement(labeled: "A", in: try accessibilityElements(in: staleView))
        staleView.appliesViewportTranslation = false
        guard !current.accessibilityActivate(), staleCallbackCount == 0, notifications.isEmpty else {
            throw GoldenError.message("coordinate-mode invalidation accepted a stale action")
        }
        current = try accessibilityElement(labeled: "A", in: try accessibilityElements(in: staleView))
        try staleView.setXhtml(
            "<html><body><p><a href=\"https://example.com/b\">B</a></p></body></html>"
        )
        guard !current.accessibilityActivate(),
              staleCallbackCount == 0,
              notifications == [.layoutChanged] else {
            throw GoldenError.message("layout replacement accepted a stale accessibility action")
        }

        let reentrantView = makeAccessibilityTestView()
        try reentrantView.setXhtml(
            "<html><body><p><a href=\"https://example.com/old\">Old</a></p></body></html>"
        )
        let old = try accessibilityElement(
            labeled: "Old",
            in: try accessibilityElements(in: reentrantView)
        )
        let extractionAttempts = reentrantView.accessibilityExtractionAttemptCount
        var reentrantCallbackCount = 0
        reentrantView.onAction = { action in
            reentrantCallbackCount += 1
            guard action.kind == .link(target: "https://example.com/old") else {
                return false
            }
            try? reentrantView.setXhtml(
                "<html><body><p><a href=\"https://example.com/new\">New</a></p></body></html>"
            )
            return true
        }
        guard old.accessibilityActivate(),
              reentrantCallbackCount == 1,
              reentrantView.accessibilityExtractionAttemptCount == extractionAttempts,
              !old.accessibilityActivate(),
              reentrantCallbackCount == 1 else {
            throw GoldenError.message("reentrant accessibility activation reused stale state")
        }

        let exhausted = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height),
            sourceGeneration: PineCheckedGeneration(),
            layoutGeneration: PineCheckedGeneration(),
            accessibilityGeneration: PineCheckedGeneration(value: UInt64.max - 2)
        )
        exhausted.accessibilityNotificationObserver = { _, _ in }
        var exhaustedCallbackCount = 0
        exhausted.onAction = { _ in
            exhaustedCallbackCount += 1
            return true
        }
        try exhausted.setXhtml(
            "<html><body><p><a href=\"https://example.com/last\">Last</a></p></body></html>"
        )
        let lastFresh = try accessibilityElement(
            labeled: "Last",
            in: try accessibilityElements(in: exhausted)
        )
        guard exhausted.accessibilityGenerationValue == UInt64.max - 1,
              !exhausted.accessibilityGenerationIsExhausted,
              lastFresh.accessibilityActivate(),
              exhaustedCallbackCount == 1 else {
            throw GoldenError.message("last fresh accessibility generation did not activate")
        }
        let extractionAttemptsBeforeExhaustion = exhausted.accessibilityExtractionAttemptCount
        exhausted.viewportOrigin = CGPoint(x: 0, y: 1)
        guard !exhausted.accessibilityGenerationIsExhausted,
              exhausted.accessibilityGenerationValue == UInt64.max,
              exhausted.accessibilityExtractionAttemptCount == extractionAttemptsBeforeExhaustion,
              !lastFresh.accessibilityActivate(),
              exhaustedCallbackCount == 1 else {
            throw GoldenError.message("last fresh dirty accessibility generation was not retained")
        }
        exhausted.appliesViewportTranslation = false
        guard exhausted.accessibilityGenerationIsExhausted,
              exhausted.accessibilityGenerationValue == UInt64.max,
              exhausted.accessibilityElementCount() == 0,
              exhausted.nativeAccessibilityItems.isEmpty,
              exhausted.accessibilityExtractionAttemptCount == extractionAttemptsBeforeExhaustion,
              !lastFresh.accessibilityActivate(),
              exhaustedCallbackCount == 1 else {
            throw GoldenError.message("consecutive dirty invalidation retained live state")
        }
        exhausted.viewportOrigin = CGPoint(x: 0, y: 2)
        try exhausted.setXhtml(
            "<html><body><p><a href=\"https://example.com/new\">New</a></p></body></html>"
        )
        guard exhausted.accessibilityGenerationIsExhausted,
              exhausted.accessibilityElementCount() == 0,
              !lastFresh.accessibilityActivate(),
              exhaustedCallbackCount == 1 else {
            throw GoldenError.message("exhausted accessibility generation was reused")
        }
    }

    private static func verifyAccessibilityGeometrySynchronization() throws {
        let view = makeAccessibilityTestView()
        var notifications: [UIAccessibility.Notification] = []
        view.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }
        view.appliesViewportTranslation = false
        view.viewportOrigin = CGPoint(x: 1, y: 2)
        view.visibleViewportSize = CGSize(width: width - 10, height: height - 10)
        try waitForMainRunLoopTurn("detached accessibility geometry configuration")
        guard notifications.isEmpty else {
            throw GoldenError.message("detached geometry configuration posted accessibility")
        }

        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: width, height: height))
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        window.rootViewController?.view.addSubview(view)
        defer { window.isHidden = true }
        try view.setXhtml(PineNativeRendererSample.sampleXhtmlFixture)
        view.layoutIfNeeded()
        try waitForMainRunLoopTurn("initial accessibility geometry layout")
        notifications.removeAll()
        view.layer.displayIfNeeded()
        guard !view.layer.needsDisplay() else {
            throw GoldenError.message("accessibility geometry test could not clear redraw state")
        }

        view.appliesViewportTranslation = true
        guard view.layer.needsDisplay() else {
            throw GoldenError.message("coordinate-mode change did not request redraw")
        }
        try waitForMainRunLoopTurn("coordinate-mode accessibility notification")
        guard notifications == [.layoutChanged] else {
            throw GoldenError.message(
                "coordinate-mode change notified \(notifications.count) times"
            )
        }

        view.layer.displayIfNeeded()
        notifications.removeAll()
        view.appliesViewportTranslation = true
        try waitForMainRunLoopTurn("equal coordinate-mode setter")
        guard !view.layer.needsDisplay(), notifications.isEmpty else {
            throw GoldenError.message("equal coordinate-mode setter redrew or notified")
        }

        view.viewportOrigin = CGPoint(x: 3, y: 4)
        guard view.layer.needsDisplay() else {
            throw GoldenError.message("standalone viewport-origin change did not request redraw")
        }
        try waitForMainRunLoopTurn("viewport-origin accessibility notification")
        guard notifications == [.layoutChanged] else {
            throw GoldenError.message("standalone viewport-origin change did not notify exactly once")
        }

        view.layer.displayIfNeeded()
        notifications.removeAll()
        view.viewportOrigin = CGPoint(x: 3, y: 4)
        try waitForMainRunLoopTurn("equal viewport-origin setter")
        guard !view.layer.needsDisplay(), notifications.isEmpty else {
            throw GoldenError.message("equal viewport-origin setter redrew or notified")
        }

        view.visibleViewportSize = CGSize(width: width - 20, height: height - 20)
        guard view.layer.needsDisplay() else {
            throw GoldenError.message("standalone viewport-size change did not request redraw")
        }
        try waitForMainRunLoopCondition(
            "standalone viewport-size layout notification",
            diagnostics: {
                "notifications=\(notifications.map { $0.rawValue }) " +
                    "needsLayout=\(view.layer.needsLayout())"
            }
        ) {
            // setNeedsLayout is asynchronous; force the pending layout so this test does not
            // depend on the simulator processing it within an arbitrary wall-clock delay.
            view.layoutIfNeeded()
            return !notifications.isEmpty
        }
        try waitForMainRunLoopTurn("standalone viewport-size duplicate-notification check")
        guard notifications == [.layoutChanged] else {
            throw GoldenError.message(
                "standalone viewport-size change did not notify exactly once: " +
                    "notifications=\(notifications.map { $0.rawValue })"
            )
        }

        let scrollView = PineNativeScrollView(
            frame: CGRect(x: 0, y: 0, width: width, height: 240)
        )
        var scrollNotifications: [UIAccessibility.Notification] = []
        scrollView.textView.accessibilityNotificationObserver = { notification, _ in
            scrollNotifications.append(notification)
        }
        window.rootViewController?.view.addSubview(scrollView)
        try scrollView.setXhtml(PineNativeRendererSample.longXhtmlFixture())
        scrollView.layoutIfNeeded()
        try waitForMainRunLoopTurn("scroll accessibility initial layout")
        scrollNotifications.removeAll()
        scrollView.contentOffset = CGPoint(x: 0, y: 1)
        scrollView.scrollViewDidScroll(scrollView)
        try waitForMainRunLoopTurn("document-child scroll accessibility notification check")
        guard scrollNotifications.isEmpty else {
            throw GoldenError.message("document-child scroll posted standalone layout notification")
        }
    }

    private static func verifyVerticalScrollRange(viewportSized: Bool = false) throws {
        let scroll = PineNativeScrollView(frame: CGRect(x: 0, y: 0, width: 96, height: 160))
        if viewportSized { scroll.useViewportSizedCanvas() }
        let columns = String(repeating: "<p>待合室</p>", count: 10)
        try scroll.setXhtml("<html><body style='writing-mode: vertical-rl'><p>冒頭</p>\(columns)<p>末尾</p></body></html>")
        scroll.layoutSubviews()
        if viewportSized && scroll.textView.frame != scroll.bounds {
            throw GoldenError.message("demo canvas expanded to the full document")
        }
        guard scroll.contentSize.width > scroll.bounds.width,
              scroll.textView.visibleViewportRect.minX == 0,
              scroll.textView.nativeAccessibilityItems.contains(where: { $0.label == "冒頭" }) else {
            throw GoldenError.message("vertical text did not start at the right edge")
        }
        scroll.contentOffset = .zero
        scroll.scrollViewDidScroll(scroll)
        guard scroll.textView.visibleViewportRect.minX < 0,
              scroll.textView.nativeAccessibilityItems.contains(where: { $0.label == "末尾" }) else {
            throw GoldenError.message("leftmost column cannot be reached")
        }
        if viewportSized {
            try scroll.setXhtml("<html><body>\(columns)</body></html>")
            scroll.layoutSubviews()
            let end = scroll.contentSize.height - scroll.bounds.height
            scroll.contentOffset = CGPoint(x: 0, y: end)
            scroll.scrollViewDidScroll(scroll)
            guard end > 0, scroll.textView.frame == scroll.bounds,
                  scroll.textView.visibleViewportRect.origin == CGPoint(x: 0, y: end) else {
                throw GoldenError.message("demo canvas lost its position after switching writing modes")
            }
        }
    }

    private static func verifyScrollViewAccessibilityUsesVisibleViewport() throws {
        let viewport = CGRect(x: 0, y: 0, width: width, height: 240)
        let endMarker = "PINE_DOCUMENT_END_MARKER"
        let body = Array(
            repeating: PineNativeRendererSample.sampleXhtmlParagraph,
            count: 96
        ).joined()
        let fixture = "<html><body>\(body)<p>\(endMarker)</p></body></html>"
        let scrollView = PineNativeScrollView(frame: viewport)
        scrollView.textView.accessibilityNotificationObserver = { _, _ in }

        try scrollView.setXhtml(fixture)
        scrollView.layoutSubviews()
        guard scrollView.textView.bounds.height > viewport.height * 2,
              scrollView.textView.visibleViewportRect == viewport,
              scrollView.textView.accessibilityExtractionAttemptCount == 0 else {
            throw GoldenError.message("scroll view did not create long content lazily")
        }

        UIGraphicsBeginImageContextWithOptions(viewport.size, true, 1)
        scrollView.textView.draw(viewport)
        UIGraphicsEndImageContext()
        scrollView.contentOffset = CGPoint(x: 0, y: 1)
        scrollView.scrollViewDidScroll(scrollView)
        scrollView.contentOffset = .zero
        scrollView.scrollViewDidScroll(scrollView)
        guard scrollView.textView.accessibilityExtractionAttemptCount == 0 else {
            throw GoldenError.message("layout, draw, or scroll eagerly extracted accessibility items")
        }

        let firstItems = scrollView.textView.nativeAccessibilityItems
        guard scrollView.textView.accessibilityExtractionAttemptCount == 1,
              !firstItems.isEmpty,
              !firstItems.contains(where: { $0.label.contains(endMarker) }) else {
            throw GoldenError.message("first scroll view accessibility query reached the document end")
        }
        guard let firstElement = scrollView.textView.accessibilityElement(at: 0)
            as? UIAccessibilityElement else {
            throw GoldenError.message("first scroll view accessibility element is missing")
        }
        let repeatedItems = scrollView.textView.nativeAccessibilityItems
        guard repeatedItems.map(\.recordIndex) == firstItems.map(\.recordIndex),
              scrollView.textView.accessibilityElement(at: 0) as AnyObject === firstElement,
              scrollView.textView.accessibilityExtractionAttemptCount == 1 else {
            throw GoldenError.message("repeated scroll view accessibility query did not reuse its cache")
        }
    }

    private static func makeAccessibilityTestView() -> PineNativeTextView {
        let view = PineNativeTextView(
            frame: CGRect(x: 0, y: 0, width: width, height: height)
        )
        view.accessibilityNotificationObserver = { _, _ in }
        return view
    }

    private static func accessibilityElements(
        in view: PineNativeTextView
    ) throws -> [UIAccessibilityElement] {
        try (0..<view.accessibilityElementCount()).map { index in
            guard let element = view.accessibilityElement(at: index) as? UIAccessibilityElement else {
                throw GoldenError.message("accessibility element is missing at index \(index)")
            }
            return element
        }
    }

    private static func accessibilityElement(
        labeled label: String,
        in elements: [UIAccessibilityElement]
    ) throws -> UIAccessibilityElement {
        guard let element = elements.first(where: { $0.accessibilityLabel == label }) else {
            throw GoldenError.message("accessibility element is missing for label \(label)")
        }
        return element
    }

    private static func waitForMainRunLoopTurn(_ context: String) throws {
        var completed = false
        RunLoop.main.perform(inModes: [.default]) {
            completed = true
        }
        try waitForMainRunLoopCondition(context) {
            completed
        }
    }

    private static func waitForMainRunLoopCondition(
        _ context: String,
        timeout: TimeInterval = 0.5,
        diagnostics: () -> String = { "" },
        condition: () -> Bool
    ) throws {
        let startedAt = Date()
        let deadline = startedAt.addingTimeInterval(timeout)
        while true {
            if condition() {
                return
            }
            let now = Date()
            if now >= deadline {
                let elapsed = now.timeIntervalSince(startedAt)
                let detail = diagnostics()
                let suffix = detail.isEmpty ? "" : " (\(detail))"
                throw GoldenError.message(
                    "timed out after \(String(format: "%.3f", elapsed))s " +
                        "waiting for \(context)\(suffix)"
                )
            }
            let nextSlice = min(deadline, now.addingTimeInterval(0.005))
            _ = RunLoop.main.run(mode: .default, before: nextSlice)
        }
    }

    private static func rgbaBytes(_ image: UIImage) throws -> [UInt8] {
        guard let cgImage = image.cgImage else {
            throw GoldenError.message("image has no CGImage")
        }
        guard cgImage.width == width, cgImage.height == height else {
            throw GoldenError.message(
                "golden pixel dimensions differ: \(cgImage.width)x\(cgImage.height)"
            )
        }
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        guard let context = CGContext(
            data: &bytes,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            throw GoldenError.message("RGBA context creation failed")
        }
        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
        return bytes
    }

    // 小さな句読点の欠落や左下への移動は画面全体の画像差分の許容値に埋もれる。
    private static func verifyVerticalMarks() throws {
        let marks = "、。，．"
        let measurements = PineNativeVerticalText.Measurements()
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        for family in ["system", "HiraMinProN-W3", "HiraginoSans-W6"] {
            let font = UIFont(name: family, size: 64) ?? .systemFont(ofSize: 64)
            let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: UIColor.black]
            let box = CGRect(x: 0, y: 0, width: 64, height: marks.count * 64)
            func render(_ cache: PineNativeVerticalText.Measurements?) throws -> [UInt8] {
                let run = PineNativeVerticalText.layout(marks, height: box.height, attributes: attributes,
                                                        measurements: cache)
                let image = UIGraphicsImageRenderer(size: CGSize(width: width, height: height), format: format)
                    .image { renderer in
                        PineNativeVerticalText.draw(run, in: box, attributes: attributes, context: renderer.cgContext)
                    }
                return try rgbaBytes(image)
            }
            // 先に別の高さで測った値を再利用しても、句読点の位置や書体を引き継がない。
            _ = PineNativeVerticalText.layout(marks, height: box.height / 2, attributes: attributes,
                                               measurements: measurements)
            let pixels = try render(nil)
            guard try render(measurements) == pixels else {
                throw GoldenError.message("縦書きの計測値を再利用したときに句読点の描画が変わった")
            }
            for (row, mark) in marks.enumerated() {
                var ink = CGRect.null
                var n = 0, sx = 0, sy = 0, sxy = 0
                for y in 0..<64 {
                    for x in 0..<64 where pixels[((row * 64 + y) * width + x) * 4 + 3] > 64 {
                        ink = ink.union(CGRect(x: x, y: y, width: 1, height: 1))
                        n += 1
                        sx += x
                        sy += y
                        sxy += x * y
                    }
                }
                // 画面の y は下向き。右下がりの読点では黒い画素の x と y の共分散が正になる。
                if mark == "、", n * sxy <= sx * sy {
                    throw GoldenError.message("縦書き \(family) の読点が右下がりではない")
                }
                guard !ink.isNull, abs(ink.midX - 48) <= 3, abs(ink.midY - 16) <= 3 else {
                    throw GoldenError.message("縦書き \(family) \(mark) の墨が右上にない \(ink)")
                }
            }
        }
    }

    // 字形の違いは画面全体の画像差分の許容値に埋もれることがあるため、選ばれた書体も調べる。
    private static func verifyJapaneseGlyphs() throws {
        func fontName(_ attributes: [NSAttributedString.Key: Any]) throws -> String {
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: "直", attributes: attributes))
            guard let run = (CTLineGetGlyphRuns(line) as NSArray).firstObject,
                  let font = (CTRunGetAttributes(run as! CTRun) as NSDictionary)[kCTFontAttributeName] else {
                throw GoldenError.message("漢字の書体を取得できない")
            }
            return CTFontCopyPostScriptName(font as! CTFont) as String
        }
        let language = Locale.preferredLanguages.first ?? ""
        let plain = try fontName([.font: UIFont.systemFont(ofSize: 16)])
        // 言語の設定が効いていなければ、この後の比較は何も確かめたことにならない。
        guard plain.contains("Hira") == language.hasPrefix("ja") else {
            throw GoldenError.message("言語 \(language) の設定が書体に反映されていない: \(plain)")
        }
        let body = try fontName(PineNativeTextView().textAttributes(
            fontFamily: "system", fontSize: 16, fontWeight: 400, colorRgba: 0x0000_00ff))
        guard body.contains("Hira") else {
            throw GoldenError.message("言語 \(language) の本文が日本語の字形ではない: \(body)")
        }
    }

    private static func verifyDiffAlgorithm() throws {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let white = UIGraphicsImageRenderer(
            size: CGSize(width: width, height: height),
            format: format
        ).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        }
        let changed = UIGraphicsImageRenderer(
            size: CGSize(width: width, height: height),
            format: format
        ).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(x: 0, y: 0, width: width, height: height))
            UIColor.black.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 50, height: 50))
        }
        guard try compare(white, white).passes, try !compare(changed, white).passes else {
            throw GoldenError.message("golden diff self-test failed")
        }
    }

    private static func writeStatus(_ value: [String: Any], to directory: URL) throws {
        let data = try JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: directory.appendingPathComponent("status.json"), options: .atomic)
    }

    private enum GoldenError: Error, CustomStringConvertible {
        case message(String)

        var description: String {
            switch self {
            case .message(let message):
                return message
            }
        }
    }
}
#else
enum PineNativeGoldenCapture {
    static func run(updateGoldens _: Bool) {}
}
#endif
#endif
