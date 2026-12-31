#if canImport(XCTest)
import XCTest
import UIKit
import KumiFFI

private final class KumiUsageSmokeTapGestureRecognizer: UITapGestureRecognizer {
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

final class KumiNativeRendererUsageSmokeTests: XCTestCase {
    func testStrictStringPreservesSupplementaryScalarsAndEmbeddedNull() throws {
        let expected = "本文😀\0末尾"
        let bytes = Array(expected.utf8)

        let decoded = try bytes.withUnsafeBufferPointer { buffer in
            try strictString(
                from: buffer.baseAddress,
                bufferLength: buffer.count,
                offset: 0,
                length: buffer.count
            )
        }

        XCTAssertEqual(decoded, expected)
        XCTAssertEqual(
            try strictString(from: nil, bufferLength: 0, offset: 0, length: 0),
            ""
        )
        XCTAssertThrowsError(
            try strictString(from: nil, bufferLength: 1, offset: 0, length: 1)
        )
        XCTAssertThrowsError(
            try bytes.withUnsafeBufferPointer { buffer in
                try strictString(
                    from: buffer.baseAddress,
                    bufferLength: buffer.count,
                    offset: Int.max,
                    length: 1
                )
            }
        )
    }

    func testStrictStringRejectsEveryNonCanonicalUtf8Form() {
        let invalidInputs: [[UInt8]] = [
            [0xC0, 0xAF],
            [0x80],
            [0xF0, 0x9F, 0x98],
            [0xED, 0xA0, 0x80],
            [0xF4, 0x90, 0x80, 0x80],
        ]

        for bytes in invalidInputs {
            XCTAssertThrowsError(
                try bytes.withUnsafeBufferPointer { buffer in
                    try strictString(
                        from: buffer.baseAddress,
                        bufferLength: buffer.count,
                        offset: 0,
                        length: buffer.count
                    )
                }
            )
        }
    }

    func testCopiedActionValidationRejectsMalformedRecordsWithoutPublishingPartialCache() throws {
        let linkBytes = Array("https://例.example/😀\0x".utf8)
        let valid = KumiNativeCopiedActionRecord(
            actionId: 7,
            actionKind: UInt32(KUMI_ACTION_LINK),
            actionOffset: 0,
            actionLength: linkBytes.count,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            semantic: .hit(UInt32(KUMI_HIT_KIND_LINK)),
            storage: .hitRegions
        )
        let actions = try validateCopiedActionRecords(
            [valid],
            hitActionBuffer: linkBytes,
            accessibilityActionBuffer: []
        )
        guard case let .link(target) = actions[7]?.kind else {
            return XCTFail("valid link action was not decoded")
        }
        XCTAssertEqual(target, "https://例.example/😀\0x")

        let malformedRecords = [
            KumiNativeCopiedActionRecord(copying: valid, actionKind: 99),
            KumiNativeCopiedActionRecord(copying: valid, actionId: 0),
            KumiNativeCopiedActionRecord(copying: valid, actionOffset: Int.max),
            KumiNativeCopiedActionRecord(
                copying: valid,
                semantic: .accessibility(UInt32(KUMI_ACCESSIBILITY_ROLE_NOTE))
            ),
            KumiNativeCopiedActionRecord(copying: valid, actionLength: 0),
        ]
        for malformed in malformedRecords {
            var published: [UInt64: KumiNativeValidatedAction]?
            XCTAssertThrowsError(
                published = try validateCopiedActionRecords(
                    [valid, malformed],
                    hitActionBuffer: linkBytes,
                    accessibilityActionBuffer: []
                )
            )
            XCTAssertNil(published)
        }

        let inconsistentSection = KumiNativeCopiedActionRecord(
            copying: valid,
            sectionId: 2,
            semantic: .accessibility(UInt32(KUMI_ACCESSIBILITY_ROLE_LINK)),
            storage: .accessibility
        )
        XCTAssertThrowsError(
            try validateCopiedActionRecords(
                [valid, inconsistentSection],
                hitActionBuffer: linkBytes,
                accessibilityActionBuffer: linkBytes
            )
        )

        let inconsistentSource = KumiNativeCopiedActionRecord(
            copying: valid,
            sourceEnd: 5,
            semantic: .accessibility(UInt32(KUMI_ACCESSIBILITY_ROLE_LINK)),
            storage: .accessibility
        )
        XCTAssertThrowsError(
            try validateCopiedActionRecords(
                [valid, inconsistentSource],
                hitActionBuffer: linkBytes,
                accessibilityActionBuffer: linkBytes
            )
        )

        let noteBytes = Array("note-7".utf8)
        let inconsistentKind = KumiNativeCopiedActionRecord(
            copying: valid,
            actionKind: UInt32(KUMI_ACTION_NOTE),
            actionLength: noteBytes.count,
            semantic: .accessibility(UInt32(KUMI_ACCESSIBILITY_ROLE_NOTE)),
            storage: .accessibility
        )
        XCTAssertThrowsError(
            try validateCopiedActionRecords(
                [valid, inconsistentKind],
                hitActionBuffer: linkBytes,
                accessibilityActionBuffer: noteBytes
            )
        )

        let inconsistentPayload = KumiNativeCopiedActionRecord(
            copying: valid,
            semantic: .accessibility(UInt32(KUMI_ACCESSIBILITY_ROLE_LINK)),
            storage: .accessibility
        )
        XCTAssertThrowsError(
            try validateCopiedActionRecords(
                [valid, inconsistentPayload],
                hitActionBuffer: linkBytes,
                accessibilityActionBuffer: Array("different".utf8)
            )
        )
    }

    func testCopiedActionValidationUsesTheCompleteSemanticMatrix() throws {
        let payload = Array("payload".utf8)
        let semantics: [KumiNativeActionSemantic] = [
            .hit(UInt32(KUMI_HIT_KIND_TEXT)),
            .hit(UInt32(KUMI_HIT_KIND_IMAGE)),
            .hit(UInt32(KUMI_HIT_KIND_LINK)),
            .hit(UInt32(KUMI_HIT_KIND_NOTE)),
        ]
        for actionKind in [UInt32(KUMI_ACTION_NONE), UInt32(KUMI_ACTION_LINK), UInt32(KUMI_ACTION_NOTE)] {
            for (semanticIndex, semantic) in semantics.enumerated() {
                let interactive = actionKind != UInt32(KUMI_ACTION_NONE)
                let record = KumiNativeCopiedActionRecord(
                    actionId: interactive ? 1 : 0,
                    actionKind: actionKind,
                    actionOffset: 0,
                    actionLength: interactive ? payload.count : 0,
                    sectionId: 1,
                    sourceStart: 0,
                    sourceEnd: 1,
                    semantic: semantic,
                    storage: .hitRegions
                )
                let expected = (actionKind == UInt32(KUMI_ACTION_NONE) && semanticIndex < 2)
                    || (actionKind == UInt32(KUMI_ACTION_LINK) && semanticIndex == 2)
                    || (actionKind == UInt32(KUMI_ACTION_NOTE) && semanticIndex == 3)
                if expected {
                    XCTAssertNoThrow(
                        try validateCopiedActionRecords(
                            [record],
                            hitActionBuffer: payload,
                            accessibilityActionBuffer: []
                        )
                    )
                } else {
                    XCTAssertThrowsError(
                        try validateCopiedActionRecords(
                            [record],
                            hitActionBuffer: payload,
                            accessibilityActionBuffer: []
                        )
                    )
                }
            }
        }
    }

    func testNativeLayoutStructureValidatorRejectsEveryMalformedPayloadFamily() throws {
        var value: UInt8 = 0
        XCTAssertTrue(validateNativePointerLength(nil, length: 0))
        XCTAssertFalse(validateNativePointerLength(nil, length: 1))
        XCTAssertTrue(withUnsafePointer(to: &value) {
            validateNativePointerLength(UnsafeRawPointer($0), length: 1)
        })
        XCTAssertTrue(validateNativeRecordSpan(KumiNativeRecordSpan(offset: 2, length: 3, total: 5)))
        XCTAssertFalse(validateNativeRecordSpan(
            KumiNativeRecordSpan(offset: Int.max, length: 1, total: 5)
        ))
        XCTAssertFalse(validateNativeRecordSpan(KumiNativeRecordSpan(offset: 4, length: 2, total: 5)))

        let valid = KumiNativeChunkPayloadSpans.allFamilies(
            KumiNativeRecordSpan(offset: 0, length: 1, total: 1)
        )
        XCTAssertNoThrow(try validateNativeChunkPayloadSpans(valid))
        for family in KumiNativePayloadFamily.allCases {
            var malformed = valid
            malformed[family] = KumiNativeRecordSpan(offset: Int.max, length: 1, total: 1)
            XCTAssertThrowsError(try validateNativeChunkPayloadSpans(malformed))
        }
    }

    func testNativeActionIsAnImmutableValueWithUnsignedMetadata() {
        let action = KumiNativeAction(
            sourceGeneration: 1,
            documentVersion: 1,
            actionId: 7,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: "https://例.example/😀\0x")
        )
        let copy = action

        XCTAssertEqual(copy.sourceGeneration, UInt64(1))
        XCTAssertEqual(copy.documentVersion, UInt64(1))
        XCTAssertEqual(copy.actionId, UInt64(7))
        XCTAssertEqual(copy.sectionId, UInt32(1))
        XCTAssertEqual(copy.sourceStart, UInt32(0))
        XCTAssertEqual(copy.sourceEnd, UInt32(4))
        XCTAssertEqual(copy, action)

        let note = KumiNativeAction(
            sourceGeneration: 1,
            documentVersion: 1,
            actionId: 8,
            sectionId: 1,
            sourceStart: 5,
            sourceEnd: 6,
            kind: .note(id: "note-8")
        )
        XCTAssertEqual(note.kind, .note(id: "note-8"))
    }

    func testContentCoordinateModesConvertToDocumentCoordinatesExactlyOnce() {
        let local = CGPoint(x: 7, y: 11)
        let origin = CGPoint(x: 100, y: 200)

        XCTAssertEqual(
            kumiNativeDocumentPoint(from: local, viewportOrigin: origin, mode: .documentChild),
            local
        )
        XCTAssertEqual(
            kumiNativeDocumentPoint(from: local, viewportOrigin: origin, mode: .viewportTranslated),
            CGPoint(x: 107, y: 211)
        )
    }

    func testHitSelectionIgnoresNoneAndUsesAreaThenAggregateIndex() {
        let actions: [UInt64: KumiNativeValidatedAction] = [
            7: KumiNativeValidatedAction(
                sectionId: 1,
                sourceStart: 10,
                sourceEnd: 20,
                kind: .link(target: "https://example.com/large")
            ),
            8: KumiNativeValidatedAction(
                sectionId: 1,
                sourceStart: 21,
                sourceEnd: 30,
                kind: .note(id: "small-later")
            ),
            9: KumiNativeValidatedAction(
                sectionId: 1,
                sourceStart: 31,
                sourceEnd: 40,
                kind: .link(target: "https://example.com/small-first")
            ),
        ]
        let records = [
            KumiNativeHitTestRecord(
                aggregateIndex: 0, kind: UInt32(KUMI_HIT_KIND_TEXT), sectionId: 1,
                sourceStart: 0, sourceEnd: 4, rect: CGRect(x: 0, y: 0, width: 2, height: 2),
                actionId: 0, actionKind: UInt32(KUMI_ACTION_NONE)
            ),
            KumiNativeHitTestRecord(
                aggregateIndex: 1, kind: UInt32(KUMI_HIT_KIND_IMAGE), sectionId: 1,
                sourceStart: 4, sourceEnd: 8, rect: CGRect(x: 0, y: 0, width: 2, height: 2),
                actionId: 0, actionKind: UInt32(KUMI_ACTION_NONE)
            ),
            KumiNativeHitTestRecord(
                aggregateIndex: 2, kind: UInt32(KUMI_HIT_KIND_LINK), sectionId: 99,
                sourceStart: 31, sourceEnd: 40, rect: CGRect(x: 0, y: 0, width: 1, height: 1),
                actionId: 9, actionKind: UInt32(KUMI_ACTION_LINK)
            ),
            KumiNativeHitTestRecord(
                aggregateIndex: 5, kind: UInt32(KUMI_HIT_KIND_LINK), sectionId: 1,
                sourceStart: 10, sourceEnd: 20, rect: CGRect(x: 0, y: 0, width: 20, height: 20),
                actionId: 7, actionKind: UInt32(KUMI_ACTION_LINK)
            ),
            KumiNativeHitTestRecord(
                aggregateIndex: 4, kind: UInt32(KUMI_HIT_KIND_NOTE), sectionId: 1,
                sourceStart: 21, sourceEnd: 30, rect: CGRect(x: 0, y: 0, width: 10, height: 10),
                actionId: 8, actionKind: UInt32(KUMI_ACTION_NOTE)
            ),
            KumiNativeHitTestRecord(
                aggregateIndex: 3, kind: UInt32(KUMI_HIT_KIND_LINK), sectionId: 1,
                sourceStart: 31, sourceEnd: 40, rect: CGRect(x: 0, y: 0, width: 10, height: 10),
                actionId: 9, actionKind: UInt32(KUMI_ACTION_LINK)
            ),
        ]

        let selected = selectKumiNativeActionCandidate(
            at: CGPoint(x: 1, y: 1), records: records, actions: actions
        )

        XCTAssertEqual(selected?.aggregateIndex, 3)
        XCTAssertEqual(selected?.action.kind, .link(target: "https://example.com/small-first"))
    }

    func testHitSelectionRejectsUnsafeRectangleAreas() {
        let action = KumiNativeValidatedAction(
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: "https://example.com/valid")
        )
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
            KumiNativeHitTestRecord(
                aggregateIndex: index,
                kind: UInt32(KUMI_HIT_KIND_LINK),
                sectionId: 1,
                sourceStart: 0,
                sourceEnd: 4,
                rect: rect,
                actionId: 1,
                actionKind: UInt32(KUMI_ACTION_LINK)
            )
        }
        for record in unsafeRecords {
            XCTAssertNil(selectKumiNativeActionCandidate(
                at: .zero,
                records: [record],
                actions: [1: action]
            ))
        }
        let valid = KumiNativeHitTestRecord(
            aggregateIndex: 100,
            kind: UInt32(KUMI_HIT_KIND_LINK),
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            rect: CGRect(x: -1, y: -1, width: 2, height: 2),
            actionId: 1,
            actionKind: UInt32(KUMI_ACTION_LINK)
        )

        XCTAssertEqual(
            selectKumiNativeActionCandidate(
                at: .zero,
                records: unsafeRecords + [valid],
                actions: [1: action]
            )?.aggregateIndex,
            100
        )
    }

    func testCheckedGenerationIssuesLastTokenThenExhaustsWithoutWrapping() {
        var generation = KumiCheckedGeneration(value: UInt64.max - 1)

        XCTAssertEqual(generation.advance(), UInt64.max)
        XCTAssertNil(generation.advance())
        XCTAssertTrue(generation.isExhausted)
        XCTAssertNil(generation.advance())
        XCTAssertEqual(generation.value, UInt64.max)
    }

    func testDispatchCallbackOutcomesStalenessAndReentrancy() throws {
        let view = makeTextView()
        try view.setXhtml("<p><a href=\"https://example.com/old\">old</a></p>")
        let sourceGeneration = view.sourceGenerationValue
        let layoutGeneration = view.layoutGenerationValue
        let action = KumiNativeAction(
            sourceGeneration: sourceGeneration,
            documentVersion: 1,
            actionId: 7,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 3,
            kind: .link(target: "https://example.com/old")
        )
        var queryCount = 0
        view.actionQuery = { _, _ in
            queryCount += 1
            return KumiNativeResolvedAction(action: action, layoutGeneration: layoutGeneration)
        }

        XCTAssertFalse(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        view.onAction = { _ in false }
        XCTAssertFalse(view.dispatchAction(at: .zero, coordinateMode: .documentChild))

        var callbackCount = 0
        view.onAction = { received in
            callbackCount += 1
            XCTAssertEqual(received, action)
            try? view.setXhtml("<p>replacement</p>")
            return true
        }
        XCTAssertTrue(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(callbackCount, 1)
        XCTAssertEqual(queryCount, 2)

        view.onAction = { _ in
            callbackCount += 1
            return true
        }
        XCTAssertFalse(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(callbackCount, 1)

        let currentSource = view.sourceGenerationValue
        let staleLayoutAction = KumiNativeAction(
            sourceGeneration: currentSource,
            documentVersion: 2,
            actionId: 8,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 3,
            kind: .note(id: "stale-layout")
        )
        view.actionQuery = { _, _ in
            KumiNativeResolvedAction(action: staleLayoutAction, layoutGeneration: layoutGeneration)
        }
        XCTAssertFalse(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(callbackCount, 1)
    }

    func testViewportRelayoutAndSourceMutationAdvanceOnlyOwnedGenerations() throws {
        let view = makeTextView()
        try view.setXhtml("<p><a href=\"https://example.com\">link</a></p>")
        let initialSource = view.sourceGenerationValue
        let initialLayout = view.layoutGenerationValue

        view.visibleViewportSize = CGSize(width: 320, height: 720)
        try view.relayout()
        XCTAssertEqual(view.sourceGenerationValue, initialSource)
        XCTAssertGreaterThan(view.layoutGenerationValue, initialLayout)

        let viewportLayout = view.layoutGenerationValue
        try view.setSource("changed", format: .plainText)
        XCTAssertGreaterThan(view.sourceGenerationValue, initialSource)
        XCTAssertGreaterThan(view.layoutGenerationValue, viewportLayout)

        let unchangedSource = view.sourceGenerationValue
        let unchangedLayout = view.layoutGenerationValue
        try view.setSource("changed", format: .plainText)
        XCTAssertEqual(view.sourceGenerationValue, unchangedSource)
        XCTAssertEqual(view.layoutGenerationValue, unchangedLayout)
    }

    func testTapAfterViewportUpdateBeforeRedrawUsesCurrentViewport() throws {
        let view = KumiNativeTextView(frame: CGRect(x: 0, y: 0, width: 240, height: 120))
        view.accessibilityNotificationObserver = { _, _ in }
        let body = (0..<48).map {
            "<p><a href=\"https://example.com/\($0)\">linked paragraph \($0)</a></p>"
        }.joined()
        try view.setXhtml("<html><body>\(body)</body></html>")

        let first = findAction(in: view, mode: .viewportTranslated)
        view.viewportOrigin = CGPoint(x: 0, y: max(view.contentHeight - view.bounds.height, 0))
        let last = findAction(in: view, mode: .viewportTranslated)

        XCTAssertNotNil(first)
        XCTAssertNotNil(last)
        XCTAssertNotEqual(first?.kind, last?.kind)
    }

    func testGenerationExhaustionClearsActionStateAndNeverReusesToken() throws {
        let view = KumiNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 360, height: 720),
            sourceGeneration: KumiCheckedGeneration(value: UInt64.max - 1),
            layoutGeneration: KumiCheckedGeneration(value: UInt64.max - 1)
        )
        view.accessibilityNotificationObserver = { _, _ in }
        try view.setXhtml("<p><a href=\"https://example.com/last\">last</a></p>")
        XCTAssertEqual(view.sourceGenerationValue, UInt64.max)
        XCTAssertEqual(view.layoutGenerationValue, UInt64.max)

        let lastAction = KumiNativeAction(
            sourceGeneration: UInt64.max,
            documentVersion: 1,
            actionId: 1,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .link(target: "https://example.com/last")
        )
        var queryCount = 0
        view.actionQuery = { _, _ in
            queryCount += 1
            return KumiNativeResolvedAction(action: lastAction, layoutGeneration: UInt64.max)
        }
        var callbackCount = 0
        view.onAction = { received in
            callbackCount += 1
            return received == lastAction
        }
        XCTAssertTrue(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(queryCount, 1)
        XCTAssertEqual(callbackCount, 1)

        try view.setXhtml("<p>source overflow</p>")
        XCTAssertTrue(view.sourceGenerationIsExhausted)
        XCTAssertFalse(view.hasNativeLayout)
        XCTAssertFalse(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertFalse(view.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(queryCount, 1)
        XCTAssertEqual(callbackCount, 1)

        let layoutExhaustedView = KumiNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 360, height: 720),
            sourceGeneration: KumiCheckedGeneration(),
            layoutGeneration: KumiCheckedGeneration(value: UInt64.max - 1)
        )
        layoutExhaustedView.accessibilityNotificationObserver = { _, _ in }
        try layoutExhaustedView.setPlainText("last layout")
        let lastLayoutAction = KumiNativeAction(
            sourceGeneration: layoutExhaustedView.sourceGenerationValue,
            documentVersion: 1,
            actionId: 2,
            sectionId: 1,
            sourceStart: 0,
            sourceEnd: 4,
            kind: .note(id: "last-layout")
        )
        var layoutQueryCount = 0
        var layoutCallbackCount = 0
        layoutExhaustedView.actionQuery = { _, _ in
            layoutQueryCount += 1
            return KumiNativeResolvedAction(
                action: lastLayoutAction,
                layoutGeneration: UInt64.max
            )
        }
        layoutExhaustedView.onAction = { received in
            layoutCallbackCount += 1
            return received == lastLayoutAction
        }
        XCTAssertTrue(layoutExhaustedView.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(layoutQueryCount, 1)
        XCTAssertEqual(layoutCallbackCount, 1)
        layoutExhaustedView.visibleViewportSize = CGSize(width: 320, height: 720)
        try layoutExhaustedView.relayout()
        XCTAssertTrue(layoutExhaustedView.layoutGenerationIsExhausted)
        XCTAssertFalse(layoutExhaustedView.hasNativeLayout)
        XCTAssertFalse(layoutExhaustedView.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertFalse(layoutExhaustedView.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(layoutQueryCount, 1)
        XCTAssertEqual(layoutCallbackCount, 1)
    }

    func testTapRecognizerIsSingleAndDoesNotCancelExistingTouches() {
        let view = makeTextView()
        let taps = view.gestureRecognizers?.compactMap { $0 as? UITapGestureRecognizer } ?? []

        XCTAssertEqual(taps.count, 1)
        XCTAssertFalse(taps[0].cancelsTouchesInView)
    }

    func testTapSelectorUsesGestureStateAndConfiguredCoordinateMode() throws {
        let standalone = KumiNativeTextView(frame: CGRect(x: 0, y: 0, width: 240, height: 120))
        standalone.accessibilityNotificationObserver = { _, _ in }
        try standalone.setPlainText("standalone")
        standalone.viewportOrigin = CGPoint(x: 50, y: 70)
        let standaloneAction = KumiNativeAction(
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
            return KumiNativeResolvedAction(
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
        XCTAssertEqual(standaloneQueryCount, 0)
        XCTAssertEqual(standaloneCallbackCount, 0)

        invokeTapSelector(on: standalone, state: .ended, location: localPoint)
        XCTAssertEqual(standaloneQueryCount, 1)
        XCTAssertEqual(standaloneCallbackCount, 1)
        XCTAssertEqual(standalonePoint, CGPoint(x: 57, y: 81))

        let scrollView = KumiNativeScrollView(frame: CGRect(x: 0, y: 0, width: 240, height: 120))
        scrollView.textView.accessibilityNotificationObserver = { _, _ in }
        try scrollView.setPlainText("document child")
        scrollView.textView.viewportOrigin = CGPoint(x: 50, y: 70)
        let child = scrollView.textView
        let childAction = KumiNativeAction(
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
            return KumiNativeResolvedAction(
                action: childAction,
                layoutGeneration: child.layoutGenerationValue
            )
        }
        child.onAction = { received in
            childCallbackCount += 1
            return received == childAction
        }
        invokeTapSelector(on: child, state: .ended, location: localPoint)

        XCTAssertTrue(child.superview === scrollView)
        XCTAssertFalse(child.appliesViewportTranslation)
        XCTAssertEqual(childQueryCount, 1)
        XCTAssertEqual(childCallbackCount, 1)
        XCTAssertEqual(childPoint, localPoint)
    }

    func testLayoutFailureAndEmptyClearRejectOldActions() throws {
        let failing = makeTextView()
        try failing.setXhtml("<p><a href=\"https://example.com/old\">old</a></p>")
        let failedLayoutGeneration = failing.layoutGenerationValue
        let failedAction = KumiNativeAction(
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
            return KumiNativeResolvedAction(
                action: failedAction,
                layoutGeneration: failedLayoutGeneration
            )
        }
        failing.onAction = { received in
            failedCallbackCount += 1
            return received == failedAction
        }
        XCTAssertTrue(failing.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertThrowsError(try failing.setXhtml("<html><body><p>broken</body></html>"))
        XCTAssertNotEqual(failing.layoutGenerationValue, failedLayoutGeneration)
        XCTAssertFalse(failing.hasNativeLayout)
        XCTAssertFalse(failing.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(failedQueryCount, 2)
        XCTAssertEqual(failedCallbackCount, 1)

        let empty = makeTextView()
        try empty.setPlainText("old")
        let emptyLayoutGeneration = empty.layoutGenerationValue
        let emptyAction = KumiNativeAction(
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
            return KumiNativeResolvedAction(
                action: emptyAction,
                layoutGeneration: emptyLayoutGeneration
            )
        }
        empty.onAction = { received in
            emptyCallbackCount += 1
            return received == emptyAction
        }
        XCTAssertTrue(empty.dispatchAction(at: .zero, coordinateMode: .documentChild))
        try empty.setPlainText("")
        XCTAssertNotEqual(empty.layoutGenerationValue, emptyLayoutGeneration)
        XCTAssertFalse(empty.hasNativeLayout)
        XCTAssertFalse(empty.dispatchAction(at: .zero, coordinateMode: .documentChild))
        XCTAssertEqual(emptyQueryCount, 2)
        XCTAssertEqual(emptyCallbackCount, 1)
    }

    func testAccessibilityContainerBuildsOnceAndReusesElementsUntilInvalidated() throws {
        let view = makeTextView()
        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)

        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 0)
        let items = view.nativeAccessibilityItems
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
        XCTAssertFalse(items.isEmpty)

        let count = view.accessibilityElementCount()
        let first = try XCTUnwrap(view.accessibilityElement(at: 0) as? UIAccessibilityElement)
        XCTAssertEqual(count, items.count)
        XCTAssertEqual(view.index(ofAccessibilityElement: first), 0)
        XCTAssertTrue(view.accessibilityElement(at: 0) as AnyObject === first)
        XCTAssertNil(view.accessibilityElement(at: -1))
        XCTAssertNil(view.accessibilityElement(at: count))
        XCTAssertEqual(
            view.index(ofAccessibilityElement: UIAccessibilityElement(accessibilityContainer: view)),
            NSNotFound
        )
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)

        view.viewportOrigin = CGPoint(x: 0, y: 1)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
        XCTAssertEqual(view.index(ofAccessibilityElement: first), NSNotFound)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 2)
        let replacement = try XCTUnwrap(view.accessibilityElement(at: 0) as? UIAccessibilityElement)
        XCTAssertFalse(replacement === first)
    }

    func testInteractiveAccessibilityElementsDispatchCopiedActionsWithExactCallbackResult() throws {
        let fixture = """
        <html><body><p>本文<a href="https://example.com/text">リンク</a><a data-kumi-noteref="note-7">※</a><img src="plain.png" width="24" height="24" alt="通常画像"/><a href="https://example.com/image"><img src="linked.png" width="24" height="24"/></a></p></body></html>
        """
        let view = makeTextView()
        try view.setXhtml(fixture)
        let elements = try accessibilityElements(in: view)
        let text = try accessibilityElement(labeled: "本文", in: elements)
        let link = try accessibilityElement(labeled: "リンク", in: elements)
        let note = try accessibilityElement(labeled: "*", in: elements)
        let image = try accessibilityElement(labeled: "通常画像", in: elements)
        let linkedImage = try accessibilityElement(
            labeled: "https://example.com/image",
            in: elements
        )

        XCTAssertEqual(link.accessibilityTraits, .link)
        XCTAssertEqual(note.accessibilityTraits, .button)
        XCTAssertEqual(linkedImage.accessibilityTraits, .link)
        XCTAssertTrue(type(of: text) === UIAccessibilityElement.self)
        XCTAssertTrue(type(of: image) === UIAccessibilityElement.self)
        XCTAssertFalse(type(of: link) === UIAccessibilityElement.self)
        XCTAssertFalse(type(of: note) === UIAccessibilityElement.self)
        XCTAssertFalse(type(of: linkedImage) === UIAccessibilityElement.self)

        var received: [KumiNativeAction] = []
        view.onAction = { action in
            received.append(action)
            return true
        }
        XCTAssertFalse(text.accessibilityActivate())
        XCTAssertFalse(image.accessibilityActivate())
        XCTAssertTrue(link.accessibilityActivate())
        XCTAssertTrue(note.accessibilityActivate())
        XCTAssertTrue(linkedImage.accessibilityActivate())
        XCTAssertEqual(received.count, 3)
        XCTAssertEqual(received[0].kind, .link(target: "https://example.com/text"))
        XCTAssertEqual(received[1].kind, .note(id: "note-7"))
        XCTAssertEqual(received[2].kind, .link(target: "https://example.com/image"))

        var rejectedCallbackCount = 0
        view.onAction = { _ in
            rejectedCallbackCount += 1
            return false
        }
        XCTAssertFalse(link.accessibilityActivate())
        XCTAssertEqual(rejectedCallbackCount, 1)
        view.onAction = nil
        XCTAssertFalse(link.accessibilityActivate())
        XCTAssertEqual(rejectedCallbackCount, 1)
    }

    func testAccessibilityActivationRejectsStaleElementsForEveryCacheInvalidation() throws {
        let fixture = "<html><body><p><a href=\"https://example.com/a\">A</a></p></body></html>"
        let view = makeTextView()
        var callbackCount = 0
        var notifications: [UIAccessibility.Notification] = []
        view.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }
        view.onAction = { _ in
            callbackCount += 1
            return true
        }
        try view.setXhtml(fixture)
        notifications.removeAll()

        var current = try accessibilityElement(labeled: "A", in: accessibilityElements(in: view))
        view.viewportOrigin = CGPoint(x: 0, y: 1)
        XCTAssertFalse(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 0)
        XCTAssertTrue(notifications.isEmpty)
        current = try accessibilityElement(labeled: "A", in: accessibilityElements(in: view))
        XCTAssertTrue(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)

        callbackCount = 0
        view.visibleViewportSize = CGSize(width: 350, height: 700)
        XCTAssertFalse(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 0)
        XCTAssertTrue(notifications.isEmpty)
        current = try accessibilityElement(labeled: "A", in: accessibilityElements(in: view))

        view.appliesViewportTranslation = false
        XCTAssertFalse(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 0)
        XCTAssertTrue(notifications.isEmpty)
        current = try accessibilityElement(labeled: "A", in: accessibilityElements(in: view))

        try view.setXhtml(
            "<html><body><p><a href=\"https://example.com/b\">B</a></p></body></html>"
        )
        XCTAssertFalse(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 0)
        XCTAssertEqual(notifications, [.layoutChanged])
        let replacement = try accessibilityElement(
            labeled: "B",
            in: accessibilityElements(in: view)
        )
        XCTAssertTrue(replacement.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
    }

    func testAccessibilityActivationRequiresCurrentCachedObjectIdentity() throws {
        let view = makeTextView()
        try view.setXhtml(
            "<html><body><p><a href=\"https://example.com/current\">Current</a></p></body></html>"
        )
        let current = try accessibilityElement(
            labeled: "Current",
            in: accessibilityElements(in: view)
        )
        let detached = try XCTUnwrap(
            view.makeDetachedAccessibilityActionElementForTesting(copying: current)
        )
        let currentIndex = view.index(ofAccessibilityElement: current)
        XCTAssertNotEqual(currentIndex, NSNotFound)
        XCTAssertEqual(view.index(ofAccessibilityElement: detached), NSNotFound)
        var callbackCount = 0
        view.onAction = { action in
            callbackCount += 1
            return action.kind == .link(target: "https://example.com/current")
        }

        XCTAssertTrue(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
        XCTAssertFalse(detached.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
        XCTAssertTrue(current.accessibilityActivate())
        XCTAssertEqual(callbackCount, 2)

        view.viewportOrigin = CGPoint(x: 0, y: 1)
        XCTAssertEqual(view.index(ofAccessibilityElement: current), NSNotFound)
        XCTAssertEqual(view.index(ofAccessibilityElement: detached), NSNotFound)
        let replacement = try accessibilityElement(
            labeled: "Current",
            in: accessibilityElements(in: view)
        )
        XCTAssertEqual(view.index(ofAccessibilityElement: replacement), currentIndex)
    }

    func testStandaloneAccessibilityGeometryChangesRedrawAndNotifyOnceWhenVisible() throws {
        let view = makeTextView()
        var notifications: [UIAccessibility.Notification] = []
        view.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }

        view.appliesViewportTranslation = false
        view.viewportOrigin = CGPoint(x: 1, y: 2)
        view.visibleViewportSize = CGSize(width: 350, height: 700)
        drainMainRunLoop()
        XCTAssertTrue(notifications.isEmpty)

        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        window.rootViewController?.view.addSubview(view)
        defer { window.isHidden = true }
        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)
        view.layoutIfNeeded()
        drainMainRunLoop()
        notifications.removeAll()
        view.layer.displayIfNeeded()
        XCTAssertFalse(view.layer.needsDisplay())

        view.appliesViewportTranslation = true
        XCTAssertTrue(view.layer.needsDisplay())
        drainMainRunLoop()
        XCTAssertEqual(notifications, [.layoutChanged])

        view.layer.displayIfNeeded()
        notifications.removeAll()
        view.appliesViewportTranslation = true
        drainMainRunLoop()
        XCTAssertFalse(view.layer.needsDisplay())
        XCTAssertTrue(notifications.isEmpty)

        view.viewportOrigin = CGPoint(x: 3, y: 4)
        XCTAssertTrue(view.layer.needsDisplay())
        drainMainRunLoop()
        XCTAssertEqual(notifications, [.layoutChanged])

        view.layer.displayIfNeeded()
        notifications.removeAll()
        view.viewportOrigin = CGPoint(x: 3, y: 4)
        drainMainRunLoop()
        XCTAssertFalse(view.layer.needsDisplay())
        XCTAssertTrue(notifications.isEmpty)

        view.visibleViewportSize = CGSize(width: 340, height: 690)
        XCTAssertTrue(view.layer.needsDisplay())
        drainMainRunLoop()
        XCTAssertEqual(notifications, [.layoutChanged])
    }

    func testScrollViewDocumentChildGeometryDoesNotPostStandaloneLayoutNotification() throws {
        let scrollView = KumiNativeScrollView(
            frame: CGRect(x: 0, y: 0, width: 360, height: 240)
        )
        var notifications: [UIAccessibility.Notification] = []
        scrollView.textView.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        window.rootViewController?.view.addSubview(scrollView)
        defer { window.isHidden = true }
        try scrollView.setXhtml(KumiNativeRendererSample.longXhtmlFixture())
        scrollView.layoutIfNeeded()
        drainMainRunLoop()
        notifications.removeAll()

        scrollView.contentOffset = CGPoint(x: 0, y: 1)
        scrollView.scrollViewDidScroll(scrollView)
        drainMainRunLoop()
        XCTAssertTrue(notifications.isEmpty)
    }

    func testAccessibilityActivationDoesNotPostForMissingRejectedOrStaleActions() throws {
        let view = makeTextView()
        var notifications: [UIAccessibility.Notification] = []
        view.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }
        try view.setXhtml(
            "<html><body><p><a href=\"https://example.com/a\">A</a></p></body></html>"
        )
        let link = try accessibilityElement(labeled: "A", in: accessibilityElements(in: view))
        notifications.removeAll()

        XCTAssertFalse(link.accessibilityActivate())
        var callbackCount = 0
        view.onAction = { _ in
            callbackCount += 1
            return false
        }
        XCTAssertFalse(link.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
        XCTAssertTrue(notifications.isEmpty)

        view.viewportOrigin = CGPoint(x: 0, y: 1)
        XCTAssertFalse(link.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
        XCTAssertTrue(notifications.isEmpty)
    }

    func testAccessibilityActivationAllowsReentrantSourceReplacementOnce() throws {
        let view = makeTextView()
        try view.setXhtml(
            "<html><body><p><a href=\"https://example.com/old\">Old</a></p></body></html>"
        )
        let old = try accessibilityElement(labeled: "Old", in: accessibilityElements(in: view))
        let extractionAttempts = view.accessibilityExtractionAttemptCount
        var callbackCount = 0
        view.onAction = { action in
            callbackCount += 1
            XCTAssertEqual(action.kind, .link(target: "https://example.com/old"))
            XCTAssertNoThrow(
                try view.setXhtml(
                    "<html><body><p><a href=\"https://example.com/new\">New</a></p></body></html>"
                )
            )
            return true
        }

        XCTAssertTrue(old.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, extractionAttempts)
        XCTAssertFalse(old.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
    }

    func testAccessibilityGenerationExhaustionClearsAndPermanentlyDisablesElements() throws {
        let view = KumiNativeTextView(
            frame: CGRect(x: 0, y: 0, width: 360, height: 720),
            sourceGeneration: KumiCheckedGeneration(),
            layoutGeneration: KumiCheckedGeneration(),
            accessibilityGeneration: KumiCheckedGeneration(value: UInt64.max - 2)
        )
        view.accessibilityNotificationObserver = { _, _ in }
        var callbackCount = 0
        view.onAction = { _ in
            callbackCount += 1
            return true
        }
        try view.setXhtml(
            "<html><body><p><a href=\"https://example.com/last\">Last</a></p></body></html>"
        )
        XCTAssertEqual(view.accessibilityGenerationValue, UInt64.max - 1)
        XCTAssertFalse(view.accessibilityGenerationIsExhausted)
        let lastFresh = try accessibilityElement(
            labeled: "Last",
            in: accessibilityElements(in: view)
        )
        XCTAssertTrue(lastFresh.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)

        let extractionAttempts = view.accessibilityExtractionAttemptCount
        view.viewportOrigin = CGPoint(x: 0, y: 1)
        XCTAssertFalse(view.accessibilityGenerationIsExhausted)
        XCTAssertEqual(view.accessibilityGenerationValue, UInt64.max)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, extractionAttempts)
        XCTAssertFalse(lastFresh.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)

        view.appliesViewportTranslation = false
        XCTAssertTrue(view.accessibilityGenerationIsExhausted)
        XCTAssertEqual(view.accessibilityGenerationValue, UInt64.max)
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.nativeAccessibilityItems, [])
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, extractionAttempts)
        XCTAssertFalse(lastFresh.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)

        view.viewportOrigin = CGPoint(x: 0, y: 2)
        try view.setXhtml(
            "<html><body><p><a href=\"https://example.com/new\">New</a></p></body></html>"
        )
        XCTAssertTrue(view.accessibilityGenerationIsExhausted)
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertFalse(lastFresh.accessibilityActivate())
        XCTAssertEqual(callbackCount, 1)
    }

    func testAccessibilityContainerClearsForEmptyZeroBoundsAndFailedLayout() throws {
        let view = makeTextView()
        var layoutNotificationCount = 0
        view.accessibilityNotificationObserver = { notification, _ in
            if notification == .layoutChanged {
                layoutNotificationCount += 1
            }
        }
        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)
        XCTAssertGreaterThan(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)

        try view.setXhtml("")
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
        let notificationsAfterEmpty = layoutNotificationCount
        view.layoutSubviews()
        view.setNeedsLayout()
        view.layoutIfNeeded()
        XCTAssertEqual(layoutNotificationCount, notificationsAfterEmpty)

        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)
        XCTAssertGreaterThan(view.accessibilityElementCount(), 0)
        let attemptsBeforeZeroBounds = view.accessibilityExtractionAttemptCount
        let notificationsBeforeZeroBounds = layoutNotificationCount
        view.bounds = .zero
        try view.relayout()
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, attemptsBeforeZeroBounds)
        try view.relayout()
        view.layoutSubviews()
        XCTAssertEqual(layoutNotificationCount, notificationsBeforeZeroBounds + 1)

        view.bounds = CGRect(x: 0, y: 0, width: 360, height: 720)
        try view.relayout()
        XCTAssertGreaterThan(view.accessibilityElementCount(), 0)
        let attemptsBeforeFailure = view.accessibilityExtractionAttemptCount
        let layoutAttemptsBeforeFailure = view.nativeLayoutAttemptCount
        let notificationsBeforeFailure = layoutNotificationCount
        XCTAssertThrowsError(try view.setXhtml("<html><body><p>broken</body></html>"))
        XCTAssertEqual(view.nativeLayoutAttemptCount, layoutAttemptsBeforeFailure + 1)
        XCTAssertEqual(layoutNotificationCount, notificationsBeforeFailure + 1)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, attemptsBeforeFailure)
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, attemptsBeforeFailure)
        view.layoutSubviews()
        view.setNeedsLayout()
        view.layoutIfNeeded()
        XCTAssertEqual(view.nativeLayoutAttemptCount, layoutAttemptsBeforeFailure + 1)
        XCTAssertEqual(layoutNotificationCount, notificationsBeforeFailure + 1)
    }

    func testAccessibilityExtractionFailureStaysEmptyUntilInvalidated() throws {
        let view = makeTextView()
        view.accessibilityItemsExtractor = { throw InjectedAccessibilityError.failed }
        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)

        XCTAssertEqual(view.nativeAccessibilityItems, [])
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)

        view.viewportOrigin = CGPoint(x: 0, y: 1)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
        XCTAssertEqual(view.accessibilityElementCount(), 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 2)
    }

    func testLayoutNotificationAndDrawingDoNotExtractAccessibility() throws {
        let view = makeTextView()
        var notifications: [UIAccessibility.Notification] = []
        view.accessibilityNotificationObserver = { notification, _ in
            notifications.append(notification)
        }

        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)
        let layoutAttempts = view.nativeLayoutAttemptCount
        view.layoutSubviews()
        view.setNeedsLayout()
        view.layoutIfNeeded()
        UIGraphicsBeginImageContextWithOptions(view.bounds.size, true, 1)
        view.draw(view.bounds)
        UIGraphicsEndImageContext()

        XCTAssertEqual(notifications.filter { $0 == .layoutChanged }.count, 1)
        XCTAssertEqual(view.nativeLayoutAttemptCount, layoutAttempts)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 0)
    }

    func testScrollViewFirstAccessibilityQueryIsLimitedToVisibleViewportAndCached() throws {
        let viewport = CGRect(x: 0, y: 0, width: 360, height: 240)
        let endMarker = "KUMI_DOCUMENT_END_MARKER"
        let body = Array(
            repeating: KumiNativeRendererSample.sampleXhtmlParagraph,
            count: 96
        ).joined()
        let fixture = "<html><body>\(body)<p>\(endMarker)</p></body></html>"
        let scrollView = KumiNativeScrollView(frame: viewport)
        scrollView.textView.accessibilityNotificationObserver = { _, _ in }

        try scrollView.setXhtml(fixture)
        scrollView.layoutSubviews()

        XCTAssertGreaterThan(scrollView.textView.bounds.height, viewport.height * 2)
        XCTAssertEqual(scrollView.textView.visibleViewportRect, viewport)
        XCTAssertEqual(scrollView.textView.accessibilityExtractionAttemptCount, 0)
        let firstItems = scrollView.textView.nativeAccessibilityItems
        XCTAssertEqual(scrollView.textView.accessibilityExtractionAttemptCount, 1)
        XCTAssertFalse(firstItems.isEmpty)
        XCTAssertFalse(firstItems.contains { $0.label.contains(endMarker) })

        let firstElement = try XCTUnwrap(
            scrollView.textView.accessibilityElement(at: 0) as? UIAccessibilityElement
        )
        XCTAssertEqual(
            scrollView.textView.nativeAccessibilityItems.map(\.recordIndex),
            firstItems.map(\.recordIndex)
        )
        XCTAssertTrue(scrollView.textView.accessibilityElement(at: 0) as AnyObject === firstElement)
        XCTAssertEqual(scrollView.textView.accessibilityExtractionAttemptCount, 1)
    }

    func testStandaloneTextViewUsesBoundsAsVisibleViewport() {
        let view = makeTextView()

        XCTAssertNil(view.visibleViewportSize)
        XCTAssertEqual(view.visibleViewportRect, view.bounds)

        view.viewportOrigin = CGPoint(x: 12, y: 34)
        XCTAssertEqual(
            view.visibleViewportRect,
            CGRect(x: 12, y: 34, width: view.bounds.width, height: view.bounds.height)
        )
    }

    func testAccessibilityFrameTranslationStillFollowsAppliesViewportTranslation() throws {
        let view = makeTextView()
        view.accessibilityItemsExtractor = {
            [
                KumiNativeAccessibilityItem(
                    recordIndex: 0,
                    sectionId: 0,
                    chunkId: 0,
                    rangeIndex: 0,
                    rectIndex: 0,
                    role: UInt32(KUMI_ACCESSIBILITY_ROLE_TEXT),
                    sourceStart: 0,
                    sourceEnd: 4,
                    label: "本文",
                    x: 20,
                    y: 50,
                    width: 100,
                    height: 30
                ),
            ]
        }
        try view.setPlainText("本文")
        view.viewportOrigin = CGPoint(x: 5, y: 20)

        let translated = try XCTUnwrap(
            view.accessibilityElement(at: 0) as? UIAccessibilityElement
        )
        XCTAssertEqual(
            translated.accessibilityFrameInContainerSpace,
            CGRect(x: 15, y: 30, width: 100, height: 30)
        )

        view.appliesViewportTranslation = false
        let documentCoordinates = try XCTUnwrap(
            view.accessibilityElement(at: 0) as? UIAccessibilityElement
        )
        XCTAssertEqual(
            documentCoordinates.accessibilityFrameInContainerSpace,
            CGRect(x: 20, y: 50, width: 100, height: 30)
        )
    }

    func testReentrantAccessibilityQueryObservesCleanEmptyCache() throws {
        let view = makeTextView()
        try view.setXhtml(KumiNativeRendererSample.sampleXhtmlFixture)
        let productionExtractor = view.accessibilityItemsExtractor
        var isInsideExtractor = false
        var reentrantCount: Int?
        view.accessibilityItemsExtractor = {
            if !isInsideExtractor {
                isInsideExtractor = true
                reentrantCount = view.accessibilityElementCount()
                isInsideExtractor = false
            }
            return try productionExtractor()
        }

        XCTAssertGreaterThan(view.accessibilityElementCount(), 0)
        XCTAssertEqual(reentrantCount, 0)
        XCTAssertEqual(view.accessibilityExtractionAttemptCount, 1)
    }

    func testVisibleAccessibilityItemsPreserveLabelsRolesAndSource() throws {
        let renderer = KumiNativeRendererSample()
        try renderer.layoutXhtml(
            KumiNativeRendererSample.sampleXhtmlFixture,
            viewportWidth: 360,
            viewportHeight: 720
        )

        XCTAssertEqual(renderer.visibleAccessibilityQueryCount, 0)
        let items = try renderer.visibleAccessibilityItems(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: 360,
            viewportHeight: 720
        )
        XCTAssertEqual(renderer.visibleAccessibilityQueryCount, 1)
        let repeatedItems = try renderer.visibleAccessibilityItems(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: 360,
            viewportHeight: 720
        )

        XCTAssertEqual(renderer.visibleAccessibilityQueryCount, 2)
        XCTAssertEqual(items.map(\.recordIndex), repeatedItems.map(\.recordIndex))
        XCTAssertEqual(Set(items.map(\.recordIndex)).count, items.count)
        XCTAssertTrue(items.contains {
            $0.label.contains("本文") && $0.role == UInt32(KUMI_ACCESSIBILITY_ROLE_TEXT)
        })
        XCTAssertTrue(items.contains {
            $0.label == "*" && $0.role == UInt32(KUMI_ACCESSIBILITY_ROLE_NOTE)
        })
        XCTAssertTrue(items.contains {
            $0.label == "挿絵" && $0.role == UInt32(KUMI_ACCESSIBILITY_ROLE_IMAGE)
        })
        XCTAssertTrue(items.allSatisfy { $0.sourceEnd > $0.sourceStart })
        XCTAssertTrue(items.allSatisfy { $0.width > 0 && $0.height > 0 })
    }

    func testVisibleAccessibilityItemsPreserveVerticalGeometry() throws {
        let renderer = KumiNativeRendererSample()
        try renderer.layoutXhtml(
            KumiNativeRendererSample.verticalXhtmlFixture,
            viewportWidth: 360,
            viewportHeight: 720
        )

        let items = try renderer.visibleAccessibilityItems(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: 360,
            viewportHeight: 720
        )

        XCTAssertTrue(items.contains { $0.label == "12" && $0.height > 0 })
        XCTAssertTrue(items.contains { $0.label.contains("縦書き") && $0.height > $0.width })
    }

    func testVerticalTextContractUsesUnicodeOrientation() {
        XCTAssertFalse(KumiNativeVerticalText.isVertical(writingMode: 0))
        XCTAssertTrue(KumiNativeVerticalText.isVertical(writingMode: 1))
        XCTAssertFalse(KumiNativeVerticalText.shouldRotateClockwise("縦"))
        XCTAssertTrue(KumiNativeVerticalText.shouldRotateClockwise("A"))
    }

    func testVerticalXhtmlReachesEveryTextDrawKind() throws {
        let sink = try KumiNativeRendererSample().recordVisibleVerticalXhtmlFixture()

        XCTAssertTrue(
            KumiNativeRendererSample.verticalXhtmlFixture.contains("日本語組版のページを読む。")
        )
        XCTAssertTrue(sink.hasVerticalTextRun)
        XCTAssertTrue(sink.hasVerticalRuby)
        XCTAssertTrue(sink.hasVerticalInlineAtom)
    }

    func testVisibleXhtmlFixtureSmoke() throws {
        let result = try runVisibleXhtmlFixtureSmoke()

        XCTAssertTrue(result.hasExpectedFixturePayloads)
        XCTAssertTrue(result.hasSingleVisibleDrawPass)
        XCTAssertTrue(result.hasHostShaperCallbacks)
        XCTAssertTrue(result.hasExpectedFixtureTexts)
        XCTAssertTrue(result.hasExpectedFixtureGeometry)
        XCTAssertTrue(result.hasExpectedFixtureStyles)
        XCTAssertTrue(result.hasExpectedFixtureSourceMapping)
        XCTAssertTrue(result.hasVisiblePayloadSourceMapping)
        XCTAssertTrue(result.layoutFreed)
        XCTAssertEqual(result.layoutPassCount, 1)
        XCTAssertEqual(result.drawVisibleCallCount, 1)
        XCTAssertGreaterThan(result.hostShapeRunCount, 0)
        XCTAssertGreaterThan(result.visiblePayloadSourceMatchCount, 0)
        XCTAssertEqual(result.visiblePayloadSourceMismatchCount, 0)
        XCTAssertGreaterThan(result.textRunCount, 0)
        XCTAssertGreaterThan(result.rubyCount, 0)
        XCTAssertGreaterThan(result.inlineAtomCount, 0)
        XCTAssertGreaterThan(result.imageCount, 0)
    }

    func testScrollingXhtmlFixtureSmoke() throws {
        let result = try runScrollingXhtmlFixtureSmoke()

        XCTAssertTrue(result.hasExpectedFixturePayloads)
        XCTAssertTrue(result.hasExpectedFixtureTexts)
        XCTAssertTrue(result.hasExpectedFixtureGeometry)
        XCTAssertTrue(result.hasExpectedFixtureStyles)
        XCTAssertTrue(result.hasExpectedFixtureSourceMapping)
        XCTAssertTrue(result.hasScrollableContent)
        XCTAssertTrue(result.hasFullScrollRange)
        XCTAssertTrue(result.hasMultiFrameVisibleChunks)
        XCTAssertTrue(result.hasRetainedLayoutAcrossScrollFrames)
        XCTAssertTrue(result.hasHostShaperCallbacks)
        XCTAssertTrue(result.hasStableVisibleBuffer)
        XCTAssertTrue(result.hasScrolledVisibleChunkRange)
        XCTAssertTrue(result.hasScrolledDrawEventRange)
        XCTAssertTrue(result.hasVisibleChunkPayloadSlices)
        XCTAssertTrue(result.hasVisiblePayloadSourceMapping)
        XCTAssertTrue(result.hasMultiFrameVisiblePayloads)
        XCTAssertTrue(result.hasMultiFrameFixturePayloads)
        XCTAssertTrue(result.layoutFreed)
        XCTAssertEqual(result.layoutPassCount, 1)
        XCTAssertEqual(result.drawVisibleCallCount, result.frameCount)
        XCTAssertGreaterThan(result.hostShapeRunCount, 0)
        XCTAssertGreaterThan(result.frameCount, 0)
        XCTAssertGreaterThan(result.visibleChunkCount, 0)
        XCTAssertEqual(result.visibleBufferResizeCount, 0)
        XCTAssertGreaterThan(result.visibleChunkIndexSpan, 0)
        XCTAssertGreaterThan(result.drawEventYSpan, result.viewportHeight)
        XCTAssertGreaterThan(result.visiblePayloadSliceCount, 0)
        XCTAssertGreaterThan(result.visiblePayloadSliceFrameCount, 1)
        XCTAssertGreaterThan(result.visiblePayloadSourceMatchCount, 0)
        XCTAssertEqual(result.visiblePayloadSourceMismatchCount, 0)
        XCTAssertGreaterThan(result.visibleChunkFrameCount, 1)
        XCTAssertGreaterThan(result.visibleFrameCount, 1)
        XCTAssertGreaterThan(result.textRunFrameCount, 1)
        XCTAssertGreaterThan(result.rubyFrameCount, 1)
        XCTAssertGreaterThan(result.inlineAtomFrameCount, 1)
        XCTAssertGreaterThan(result.imageFrameCount, 1)
        XCTAssertGreaterThan(result.contentHeight, result.viewportHeight)
        XCTAssertLessThanOrEqual(result.lastViewportY + result.viewportHeight, result.contentHeight)
        XCTAssertGreaterThan(result.textRunCount, 0)
        XCTAssertGreaterThan(result.rubyCount, 0)
        XCTAssertGreaterThan(result.inlineAtomCount, 0)
        XCTAssertGreaterThan(result.imageCount, 0)
    }

    private func makeTextView() -> KumiNativeTextView {
        let view = KumiNativeTextView(frame: CGRect(x: 0, y: 0, width: 360, height: 720))
        view.accessibilityNotificationObserver = { _, _ in }
        return view
    }

    private func accessibilityElements(
        in view: KumiNativeTextView
    ) throws -> [UIAccessibilityElement] {
        try (0..<view.accessibilityElementCount()).map { index in
            try XCTUnwrap(view.accessibilityElement(at: index) as? UIAccessibilityElement)
        }
    }

    private func accessibilityElement(
        labeled label: String,
        in elements: [UIAccessibilityElement]
    ) throws -> UIAccessibilityElement {
        try XCTUnwrap(elements.first { $0.accessibilityLabel == label })
    }

    private func drainMainRunLoop() {
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
    }

    private func findAction(
        in view: KumiNativeTextView,
        mode: KumiNativeContentCoordinateMode
    ) -> KumiNativeAction? {
        var found: KumiNativeAction?
        view.onAction = { action in
            found = action
            return true
        }
        for y in stride(from: CGFloat(1), to: view.bounds.height, by: 4) {
            for x in [CGFloat(1), 20, 60, 120] {
                if view.dispatchAction(at: CGPoint(x: x, y: y), coordinateMode: mode) {
                    return found
                }
            }
        }
        return nil
    }

    private func invokeTapSelector(
        on view: KumiNativeTextView,
        state: UIGestureRecognizer.State,
        location: CGPoint
    ) {
        let recognizer = KumiUsageSmokeTapGestureRecognizer(state: state, location: location)
        _ = view.perform(
            #selector(KumiNativeTextView.handleTap(_:)),
            with: recognizer
        )
    }

    private enum InjectedAccessibilityError: Error {
        case failed
    }
}
#endif
