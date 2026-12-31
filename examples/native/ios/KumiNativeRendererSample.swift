import Foundation
import KumiFFI

#if canImport(CoreText)
import CoreText
#endif

#if canImport(UIKit)
import UIKit
#endif

public struct KumiNativeAction: Equatable {
    public enum Kind: Equatable {
        case link(target: String)
        case note(id: String)
    }

    public let sourceGeneration: UInt64
    public let documentVersion: UInt64
    public let actionId: UInt64
    public let sectionId: UInt32
    public let sourceStart: UInt32
    public let sourceEnd: UInt32
    public let kind: Kind

    public init(
        sourceGeneration: UInt64,
        documentVersion: UInt64,
        actionId: UInt64,
        sectionId: UInt32,
        sourceStart: UInt32,
        sourceEnd: UInt32,
        kind: Kind
    ) {
        self.sourceGeneration = sourceGeneration
        self.documentVersion = documentVersion
        self.actionId = actionId
        self.sectionId = sectionId
        self.sourceStart = sourceStart
        self.sourceEnd = sourceEnd
        self.kind = kind
    }
}

internal struct KumiCheckedGeneration {
    private(set) var value: UInt64
    private(set) var isExhausted = false

    init(value: UInt64 = 0) {
        self.value = value
    }

    mutating func advance() -> UInt64? {
        guard !isExhausted else {
            return nil
        }
        let (next, overflow) = value.addingReportingOverflow(1)
        guard !overflow else {
            isExhausted = true
            return nil
        }
        value = next
        return next
    }
}

internal enum KumiNativeContentCoordinateMode {
    case documentChild
    case viewportTranslated
}

internal func kumiNativeDocumentPoint(
    from localPoint: CGPoint,
    viewportOrigin: CGPoint,
    mode: KumiNativeContentCoordinateMode
) -> CGPoint {
    switch mode {
    case .documentChild:
        return localPoint
    case .viewportTranslated:
        return CGPoint(
            x: localPoint.x + viewportOrigin.x,
            y: localPoint.y + viewportOrigin.y
        )
    }
}

internal struct KumiNativeHitTestRecord {
    let aggregateIndex: Int
    let kind: UInt32
    let sectionId: UInt32
    let sourceStart: UInt32
    let sourceEnd: UInt32
    let rect: CGRect
    let actionId: UInt64
    let actionKind: UInt32
}

internal struct KumiNativeSelectedAction {
    let aggregateIndex: Int
    let actionId: UInt64
    let action: KumiNativeValidatedAction
}

internal struct KumiNativeResolvedAction {
    let action: KumiNativeAction
    let layoutGeneration: UInt64
}

internal func selectKumiNativeActionCandidate(
    at point: CGPoint,
    records: [KumiNativeHitTestRecord],
    actions: [UInt64: KumiNativeValidatedAction]
) -> KumiNativeSelectedAction? {
    var selected: (record: KumiNativeHitTestRecord, action: KumiNativeValidatedAction, area: CGFloat)?
    for record in records {
        guard record.actionKind != UInt32(KUMI_ACTION_NONE),
              record.rect.width > 0,
              record.rect.height > 0,
              record.rect.minX <= point.x,
              point.x < record.rect.maxX,
              record.rect.minY <= point.y,
              point.y < record.rect.maxY,
              let action = actions[record.actionId],
              action.sectionId == record.sectionId,
              action.sourceStart == record.sourceStart,
              action.sourceEnd == record.sourceEnd,
              actionKind(action.kind) == record.actionKind,
              actionSemanticMatches(.hit(record.kind), actionKind: record.actionKind) else {
            continue
        }
        let area = record.rect.width * record.rect.height
        guard area.isFinite, area > 0 else {
            continue
        }
        if let current = selected,
           current.area < area
            || (current.area == area && current.record.aggregateIndex < record.aggregateIndex) {
            continue
        }
        selected = (record, action, area)
    }
    guard let selected else {
        return nil
    }
    return KumiNativeSelectedAction(
        aggregateIndex: selected.record.aggregateIndex,
        actionId: selected.record.actionId,
        action: selected.action
    )
}

internal enum KumiNativeActionSemantic: Equatable {
    case hit(UInt32)
    case accessibility(UInt32)
}

internal enum KumiNativeActionStorage: Equatable {
    case hitRegions
    case accessibility
}

internal struct KumiNativeCopiedActionRecord {
    let actionId: UInt64
    let actionKind: UInt32
    let actionOffset: Int
    let actionLength: Int
    let sectionId: UInt32
    let sourceStart: UInt32
    let sourceEnd: UInt32
    let semantic: KumiNativeActionSemantic
    let storage: KumiNativeActionStorage

    init(
        actionId: UInt64,
        actionKind: UInt32,
        actionOffset: Int,
        actionLength: Int,
        sectionId: UInt32,
        sourceStart: UInt32,
        sourceEnd: UInt32,
        semantic: KumiNativeActionSemantic,
        storage: KumiNativeActionStorage
    ) {
        self.actionId = actionId
        self.actionKind = actionKind
        self.actionOffset = actionOffset
        self.actionLength = actionLength
        self.sectionId = sectionId
        self.sourceStart = sourceStart
        self.sourceEnd = sourceEnd
        self.semantic = semantic
        self.storage = storage
    }

    init(
        copying record: KumiNativeCopiedActionRecord,
        actionId: UInt64? = nil,
        actionKind: UInt32? = nil,
        actionOffset: Int? = nil,
        actionLength: Int? = nil,
        sectionId: UInt32? = nil,
        sourceStart: UInt32? = nil,
        sourceEnd: UInt32? = nil,
        semantic: KumiNativeActionSemantic? = nil,
        storage: KumiNativeActionStorage? = nil
    ) {
        self.init(
            actionId: actionId ?? record.actionId,
            actionKind: actionKind ?? record.actionKind,
            actionOffset: actionOffset ?? record.actionOffset,
            actionLength: actionLength ?? record.actionLength,
            sectionId: sectionId ?? record.sectionId,
            sourceStart: sourceStart ?? record.sourceStart,
            sourceEnd: sourceEnd ?? record.sourceEnd,
            semantic: semantic ?? record.semantic,
            storage: storage ?? record.storage
        )
    }
}

internal struct KumiNativeValidatedAction: Equatable {
    let sectionId: UInt32
    let sourceStart: UInt32
    let sourceEnd: UInt32
    let kind: KumiNativeAction.Kind
}

internal struct KumiNativeRecordSpan: Equatable {
    let offset: Int
    let length: Int
    let total: Int
}

internal enum KumiNativePayloadFamily: Int, CaseIterable {
    case textRuns
    case images
    case ruby
    case visuals
    case inlineAtoms
    case accessibility
    case hitRegions
}

internal struct KumiNativeChunkPayloadSpans {
    private var spans: [KumiNativeRecordSpan]

    static func allFamilies(_ span: KumiNativeRecordSpan) -> Self {
        Self(spans: Array(repeating: span, count: KumiNativePayloadFamily.allCases.count))
    }

    subscript(family: KumiNativePayloadFamily) -> KumiNativeRecordSpan {
        get { spans[family.rawValue] }
        set { spans[family.rawValue] = newValue }
    }
}

internal func validateNativePointerLength(
    _ pointer: UnsafeRawPointer?,
    length: Int
) -> Bool {
    length >= 0 && (length == 0 || pointer != nil)
}

internal func validateNativeRecordSpan(_ span: KumiNativeRecordSpan) -> Bool {
    span.offset >= 0
        && span.length >= 0
        && span.total >= 0
        && span.offset <= span.total
        && span.length <= span.total - span.offset
}

internal func validateNativeChunkPayloadSpans(
    _ payload: KumiNativeChunkPayloadSpans
) throws {
    for family in KumiNativePayloadFamily.allCases {
        guard validateNativeRecordSpan(payload[family]) else {
            throw KumiNativeRendererError.invalidLayoutStructure
        }
    }
}

internal func strictString(
    from base: UnsafePointer<UInt8>?,
    bufferLength: Int,
    offset: Int,
    length: Int
) throws -> String {
    guard bufferLength >= 0,
          offset >= 0,
          length >= 0,
          offset <= bufferLength,
          length <= bufferLength - offset,
          length == 0 || base != nil else {
        throw KumiNativeRendererError.invalidUtf8Span
    }
    guard length > 0 else {
        return ""
    }
    let bytes = UnsafeBufferPointer(start: base!.advanced(by: offset), count: length)
    guard let value = String(bytes: bytes, encoding: .utf8) else {
        throw KumiNativeRendererError.invalidUtf8
    }
    return value
}

internal func validateCopiedActionRecords(
    _ records: [KumiNativeCopiedActionRecord],
    hitActionBuffer: [UInt8],
    accessibilityActionBuffer: [UInt8]
) throws -> [UInt64: KumiNativeValidatedAction] {
    var actions: [UInt64: KumiNativeValidatedAction] = [:]
    var payloads: [UInt64: [UInt8]] = [:]

    for record in records {
        let buffer = record.storage == .hitRegions ? hitActionBuffer : accessibilityActionBuffer
        guard record.actionOffset >= 0,
              record.actionLength >= 0,
              record.actionOffset <= buffer.count,
              record.actionLength <= buffer.count - record.actionOffset,
              record.sourceStart <= record.sourceEnd else {
            throw KumiNativeRendererError.invalidActionDescriptor
        }

        if record.actionKind == UInt32(KUMI_ACTION_NONE) {
            guard record.actionId == 0,
                  record.actionOffset == 0,
                  record.actionLength == 0,
                  actionSemanticMatches(record.semantic, actionKind: record.actionKind) else {
                throw KumiNativeRendererError.invalidActionDescriptor
            }
            continue
        }

        guard record.actionKind == UInt32(KUMI_ACTION_LINK)
                || record.actionKind == UInt32(KUMI_ACTION_NOTE),
              record.actionId != 0,
              record.actionLength > 0,
              actionSemanticMatches(record.semantic, actionKind: record.actionKind) else {
            throw KumiNativeRendererError.invalidActionDescriptor
        }

        let payloadEnd = record.actionOffset + record.actionLength
        let payloadBytes = Array(buffer[record.actionOffset..<payloadEnd])
        if let existing = actions[record.actionId] {
            guard existing.sectionId == record.sectionId,
                  existing.sourceStart == record.sourceStart,
                  existing.sourceEnd == record.sourceEnd,
                  payloads[record.actionId] == payloadBytes,
                  actionKind(existing.kind) == record.actionKind else {
                throw KumiNativeRendererError.inconsistentActionDescriptor
            }
            continue
        }

        let payload = try payloadBytes.withUnsafeBufferPointer { bytes in
            try strictString(
                from: bytes.baseAddress,
                bufferLength: bytes.count,
                offset: 0,
                length: bytes.count
            )
        }
        guard !payload.isEmpty else {
            throw KumiNativeRendererError.invalidActionDescriptor
        }
        let kind: KumiNativeAction.Kind = record.actionKind == UInt32(KUMI_ACTION_LINK)
            ? .link(target: payload)
            : .note(id: payload)
        actions[record.actionId] = KumiNativeValidatedAction(
            sectionId: record.sectionId,
            sourceStart: record.sourceStart,
            sourceEnd: record.sourceEnd,
            kind: kind
        )
        payloads[record.actionId] = payloadBytes
    }
    return actions
}

private func actionKind(_ kind: KumiNativeAction.Kind) -> UInt32 {
    switch kind {
    case .link:
        return UInt32(KUMI_ACTION_LINK)
    case .note:
        return UInt32(KUMI_ACTION_NOTE)
    }
}

private func actionSemanticMatches(
    _ semantic: KumiNativeActionSemantic,
    actionKind: UInt32
) -> Bool {
    switch semantic {
    case let .hit(kind):
        switch actionKind {
        case UInt32(KUMI_ACTION_NONE):
            return kind == UInt32(KUMI_HIT_KIND_TEXT) || kind == UInt32(KUMI_HIT_KIND_IMAGE)
        case UInt32(KUMI_ACTION_LINK):
            return kind == UInt32(KUMI_HIT_KIND_LINK)
        case UInt32(KUMI_ACTION_NOTE):
            return kind == UInt32(KUMI_HIT_KIND_NOTE)
        default:
            return false
        }
    case let .accessibility(role):
        switch actionKind {
        case UInt32(KUMI_ACTION_NONE):
            return role == UInt32(KUMI_ACCESSIBILITY_ROLE_TEXT)
                || role == UInt32(KUMI_ACCESSIBILITY_ROLE_IMAGE)
        case UInt32(KUMI_ACTION_LINK):
            return role == UInt32(KUMI_ACCESSIBILITY_ROLE_LINK)
        case UInt32(KUMI_ACTION_NOTE):
            return role == UInt32(KUMI_ACCESSIBILITY_ROLE_NOTE)
        default:
            return false
        }
    }
}

public struct KumiDrawTextRun {
    public let sectionId: UInt32
    public let chunkId: UInt32
    public let text: String
    public let fontFamily: String
    public let x: Float
    public let y: Float
    public let width: Float
    public let height: Float
    public let baseline: Float
    public let fontSize: Float
    public let fontWeight: UInt16
    public let lineHeight: Float
    public let colorRgba: UInt32
    public let writingMode: UInt32
}

public struct KumiDrawRuby {
    public let sectionId: UInt32
    public let chunkId: UInt32
    public let text: String
    public let fontFamily: String
    public let baseX: Float
    public let baseY: Float
    public let baseWidth: Float
    public let baseHeight: Float
    public let rubyX: Float
    public let rubyY: Float
    public let rubyWidth: Float
    public let rubyHeight: Float
    public let fontSize: Float
    public let fontWeight: UInt16
    public let lineHeight: Float
    public let colorRgba: UInt32
    public let writingMode: UInt32
}

public struct KumiDrawInlineAtom {
    public let sectionId: UInt32
    public let chunkId: UInt32
    public let kind: UInt32
    public let text: String
    public let fontFamily: String
    public let x: Float
    public let y: Float
    public let width: Float
    public let height: Float
    public let fontSize: Float
    public let fontWeight: UInt16
    public let lineHeight: Float
    public let colorRgba: UInt32
    public let writingMode: UInt32
}

public struct KumiDrawImage {
    public let sectionId: UInt32
    public let chunkId: UInt32
    public let assetId: UInt32
    public let x: Float
    public let y: Float
    public let width: Float
    public let height: Float
    public let intrinsicWidth: Float
    public let intrinsicHeight: Float
}

public struct KumiNativeAccessibilityItem: Equatable {
    public let recordIndex: Int
    public let sectionId: UInt32
    public let chunkId: UInt32
    public let rangeIndex: UInt32
    public let rectIndex: UInt32
    public let role: UInt32
    public let sourceStart: UInt32
    public let sourceEnd: UInt32
    public let label: String
    public let x: Float
    public let y: Float
    public let width: Float
    public let height: Float
    public let action: KumiNativeAction?

    public init(
        recordIndex: Int,
        sectionId: UInt32,
        chunkId: UInt32,
        rangeIndex: UInt32,
        rectIndex: UInt32,
        role: UInt32,
        sourceStart: UInt32,
        sourceEnd: UInt32,
        label: String,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
        action: KumiNativeAction? = nil
    ) {
        self.recordIndex = recordIndex
        self.sectionId = sectionId
        self.chunkId = chunkId
        self.rangeIndex = rangeIndex
        self.rectIndex = rectIndex
        self.role = role
        self.sourceStart = sourceStart
        self.sourceEnd = sourceEnd
        self.label = label
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.action = action
    }
}

#if canImport(CoreText) && canImport(UIKit)
public struct KumiNativeVerticalGlyphCell {
    public let text: String
    public let startY: CGFloat
    public let endY: CGFloat
    public let rotateClockwise: Bool
    fileprivate let offset: CGPoint
    fileprivate let size: CGSize
    fileprivate let mark: CTLine?

    public var centerY: CGFloat { (startY + endY) * 0.5 }
}

public struct KumiNativeVerticalRunLayout {
    public let cells: [KumiNativeVerticalGlyphCell]
}

public enum KumiNativeVerticalText {
    public static func isVertical(writingMode: UInt32) -> Bool {
        writingMode == UInt32(KUMI_WRITING_MODE_VERTICAL_RL)
    }

    private static func segments(_ text: [UInt16]) -> ArraySlice<KumiVerticalSegment> {
        var output = [KumiVerticalSegment](repeating: KumiVerticalSegment(), count: text.count)
        var count = 0
        guard kumi_vertical_segments(text, text.count, &output, &count) == KUMI_FFI_OK else { return [] }
        return output.prefix(count)
    }

    fileprivate static func uprightStarts(_ text: String) -> Set<Int> {
        var result = Set<Int>()
        var start = 0
        for part in segments(Array(text.utf16)) {
            if part.form != KUMI_VERTICAL_ROTATED { result.insert(start) }
            start = Int(part.end_utf16)
        }
        return result
    }

    public static func shouldRotateClockwise(_ character: Character) -> Bool {
        segments(Array(String(character).utf16)).first?.form == UInt32(KUMI_VERTICAL_ROTATED)
    }

    private static func vertical(_ attributes: [NSAttributedString.Key: Any]) -> [NSAttributedString.Key: Any] {
        var result = attributes
        result[NSAttributedString.Key(kCTVerticalFormsAttributeName as String)] = true
        return result
    }

    // 縦組みでは別の列でも同じ字が頻出する。行の高さに依存する位置だけを毎回求める。
    final class Measurements {
        fileprivate struct Key: Hashable {
            let text: String
            let font: UIFont
            let form: UInt32
        }
        fileprivate var entries: [Key: (CGSize, CTLine?, KumiVerticalMetric)] = [:]
    }

    static func layout(
        _ text: String,
        height: CGFloat,
        attributes: [NSAttributedString.Key: Any],
        measurements: Measurements? = nil
    ) -> KumiNativeVerticalRunLayout {
        guard !text.isEmpty, height > 0, let font = attributes[.font] as? UIFont else {
            return KumiNativeVerticalRunLayout(cells: [])
        }
        let units = Array(text.utf16)
        let parts = segments(units)
        let upright = vertical(attributes)
        var measured: [(text: String, rotate: Bool, size: CGSize, mark: CTLine?)] = []
        var metrics: [KumiVerticalMetric] = []
        var start = 0
        for part in parts {
            let end = Int(part.end_utf16)
            let glyph = String(decoding: units[start..<end], as: UTF16.self)
            start = end
            let rotate = part.form == KUMI_VERTICAL_ROTATED
            let key = Measurements.Key(text: glyph, font: font, form: part.form)
            if let (size, mark, metric) = measurements?.entries[key] {
                measured.append((glyph, rotate, size, mark))
                metrics.append(metric)
                continue
            }
            let size = (glyph as NSString).size(withAttributes: rotate ? attributes : upright)
            var metric = KumiVerticalMetric()
            metric.advance = Float(rotate ? size.width : font.pointSize)
            var mark: CTLine?
            if part.form == KUMI_VERTICAL_CORNER {
                // 単独の CTLine に縦字形を指定すると、縦の行全体を回転して描く前提の
                // 読点が右上がりになる。句読点は正立の字形を測り、右上への移動は Rust に任せる。
                var style = attributes
                style.removeValue(forKey: .foregroundColor)
                style[NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String)] = true
                let line = CTLineCreateWithAttributedString(NSAttributedString(string: glyph, attributes: style))
                let ink = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
                if !ink.isEmpty && !ink.isInfinite {
                    mark = line
                    metric.ink_x = Float(ink.midX)
                    metric.ink_y = Float(-ink.midY)
                    metric.ink_width = Float(ink.width)
                    metric.ink_height = Float(ink.height)
                }
            }
            measurements?.entries[key] = (size, mark, metric)
            metrics.append(metric)
            measured.append((glyph, rotate, size, mark))
        }
        var positions = [KumiVerticalPlacement](repeating: KumiVerticalPlacement(), count: parts.count)
        guard kumi_vertical_positions(metrics, metrics.count, Float(height), Float(font.pointSize),
                                      &positions) == KUMI_FFI_OK else {
            return KumiNativeVerticalRunLayout(cells: [])
        }
        return KumiNativeVerticalRunLayout(cells: zip(measured, positions).map { glyph, p in
            KumiNativeVerticalGlyphCell(
                text: glyph.text, startY: CGFloat(p.start_y), endY: CGFloat(p.end_y),
                rotateClockwise: glyph.rotate, offset: CGPoint(x: CGFloat(p.offset_x), y: CGFloat(p.offset_y)),
                size: glyph.size, mark: glyph.mark
            )
        })
    }

    static func draw(
        _ layout: KumiNativeVerticalRunLayout,
        in rect: CGRect,
        attributes: [NSAttributedString.Key: Any],
        context: CGContext
    ) {
        let upright = vertical(attributes)
        for cell in layout.cells {
            context.saveGState()
            context.translateBy(x: rect.midX + cell.offset.x, y: rect.minY + cell.centerY + cell.offset.y)
            if let mark = cell.mark {
                // Core Text の座標は上向き。テキスト行列は描画状態の保存対象外なので個別に戻す。
                let matrix = context.textMatrix
                let position = context.textPosition
                context.scaleBy(x: 1, y: -1)
                context.textMatrix = .identity
                context.textPosition = .zero
                context.setFillColor(((attributes[.foregroundColor] as? UIColor) ?? .black).cgColor)
                CTLineDraw(mark, context)
                context.textMatrix = matrix
                context.textPosition = position
            } else {
                if cell.rotateClockwise { context.rotate(by: .pi / 2) }
                (cell.text as NSString).draw(
                    at: CGPoint(x: -cell.size.width * 0.5, y: -cell.size.height * 0.5),
                    withAttributes: cell.rotateClockwise ? attributes : upright
                )
            }
            context.restoreGState()
        }
    }
}
#endif

public protocol KumiNativeDrawSink {
    func drawTextRun(_ run: KumiDrawTextRun)
    func drawRuby(_ ruby: KumiDrawRuby)
    func drawInlineAtom(_ atom: KumiDrawInlineAtom)
    func drawImage(_ image: KumiDrawImage)
}

public enum KumiNativeDrawEvent {
    case textRun(KumiDrawTextRun)
    case ruby(KumiDrawRuby)
    case inlineAtom(KumiDrawInlineAtom)
    case image(KumiDrawImage)
}

public final class KumiNativeRecordingDrawSink: KumiNativeDrawSink {
    public private(set) var events: [KumiNativeDrawEvent] = []

    public init() {}

    public var textRunCount: Int {
        events.filter { event in
            if case .textRun = event {
                return true
            }
            return false
        }.count
    }

    public var rubyCount: Int {
        events.filter { event in
            if case .ruby = event {
                return true
            }
            return false
        }.count
    }

    public var inlineAtomCount: Int {
        events.filter { event in
            if case .inlineAtom = event {
                return true
            }
            return false
        }.count
    }

    public var imageCount: Int {
        events.filter { event in
            if case .image = event {
                return true
            }
            return false
        }.count
    }

    public var hasExpectedFixtureTexts: Bool {
        containsTextRun("本文") && containsRuby("かん") && containsInlineAtom("12")
    }

    public var hasPositiveTextRunGeometry: Bool {
        events.contains { event in
            if case .textRun(let run) = event {
                return run.width > 0 && run.height > 0 && run.fontSize > 0 && run.lineHeight > 0
            }
            return false
        }
    }

    public var hasPositiveRubyGeometry: Bool {
        events.contains { event in
            if case .ruby(let ruby) = event {
                return ruby.baseWidth > 0 && ruby.baseHeight > 0 &&
                    ruby.rubyWidth > 0 && ruby.rubyHeight > 0 &&
                    ruby.fontSize > 0 && ruby.lineHeight > 0
            }
            return false
        }
    }

    public var hasPositiveInlineAtomGeometry: Bool {
        events.contains { event in
            if case .inlineAtom(let atom) = event {
                return atom.width > 0 && atom.height > 0 && atom.fontSize > 0 && atom.lineHeight > 0
            }
            return false
        }
    }

    public var hasPositiveImageGeometry: Bool {
        events.contains { event in
            if case .image(let image) = event {
                return image.width > 0 && image.height > 0 &&
                    image.intrinsicWidth > 0 && image.intrinsicHeight > 0
            }
            return false
        }
    }

    public var hasExpectedFixtureGeometry: Bool {
        hasPositiveTextRunGeometry && hasPositiveRubyGeometry &&
            hasPositiveInlineAtomGeometry && hasPositiveImageGeometry
    }

    public var hasStyledTextRun: Bool {
        events.contains { event in
            if case .textRun(let run) = event {
                return !run.fontFamily.isEmpty && run.fontWeight > 0 && run.colorRgba != 0
            }
            return false
        }
    }

    public var hasStyledRuby: Bool {
        events.contains { event in
            if case .ruby(let ruby) = event {
                return !ruby.fontFamily.isEmpty && ruby.fontWeight > 0 && ruby.colorRgba != 0
            }
            return false
        }
    }

    public var hasStyledInlineAtom: Bool {
        events.contains { event in
            if case .inlineAtom(let atom) = event {
                return !atom.fontFamily.isEmpty && atom.fontWeight > 0 && atom.colorRgba != 0
            }
            return false
        }
    }

    public var hasExpectedFixtureStyles: Bool {
        hasStyledTextRun && hasStyledRuby && hasStyledInlineAtom
    }

    public var hasVerticalTextRun: Bool {
        events.contains { event in
            if case .textRun(let run) = event {
                return KumiNativeVerticalText.isVertical(writingMode: run.writingMode)
            }
            return false
        }
    }

    public var hasVerticalRuby: Bool {
        events.contains { event in
            if case .ruby(let ruby) = event {
                return KumiNativeVerticalText.isVertical(writingMode: ruby.writingMode)
            }
            return false
        }
    }

    public var hasVerticalInlineAtom: Bool {
        events.contains { event in
            if case .inlineAtom(let atom) = event {
                return KumiNativeVerticalText.isVertical(writingMode: atom.writingMode)
            }
            return false
        }
    }

    public var hasMappedTextRun: Bool {
        events.contains { event in
            if case .textRun(let run) = event {
                return run.sectionId == 0 && run.chunkId == 0
            }
            return false
        }
    }

    public var hasMappedRuby: Bool {
        events.contains { event in
            if case .ruby(let ruby) = event {
                return ruby.sectionId == 0 && ruby.chunkId == 0
            }
            return false
        }
    }

    public var hasMappedInlineAtom: Bool {
        events.contains { event in
            if case .inlineAtom(let atom) = event {
                return atom.sectionId == 0 && atom.chunkId == 0
            }
            return false
        }
    }

    public var hasMappedImage: Bool {
        events.contains { event in
            if case .image(let image) = event {
                return image.sectionId == 0 && image.chunkId == 0
            }
            return false
        }
    }

    public var hasExpectedFixtureSourceMapping: Bool {
        hasMappedTextRun && hasMappedRuby && hasMappedInlineAtom && hasMappedImage
    }

    public var drawEventYSpan: Float {
        var minY: Float?
        var maxY: Float?
        for event in events {
            let y = drawEventY(event)
            minY = min(minY ?? y, y)
            maxY = max(maxY ?? y, y)
        }
        guard let measuredMinY = minY, let measuredMaxY = maxY else {
            return 0
        }
        return measuredMaxY - measuredMinY
    }

    public func reset() {
        events.removeAll(keepingCapacity: true)
    }

    public func drawTextRun(_ run: KumiDrawTextRun) {
        events.append(.textRun(run))
    }

    public func drawRuby(_ ruby: KumiDrawRuby) {
        events.append(.ruby(ruby))
    }

    public func drawInlineAtom(_ atom: KumiDrawInlineAtom) {
        events.append(.inlineAtom(atom))
    }

    public func drawImage(_ image: KumiDrawImage) {
        events.append(.image(image))
    }

    public func containsTextRun(_ expected: String) -> Bool {
        events.contains { event in
            if case .textRun(let run) = event {
                return run.text.contains(expected)
            }
            return false
        }
    }

    public func containsRuby(_ expected: String) -> Bool {
        events.contains { event in
            if case .ruby(let ruby) = event {
                return ruby.text.contains(expected)
            }
            return false
        }
    }

    public func containsInlineAtom(_ expected: String) -> Bool {
        events.contains { event in
            if case .inlineAtom(let atom) = event {
                return atom.text.contains(expected)
            }
            return false
        }
    }

    private func drawEventY(_ event: KumiNativeDrawEvent) -> Float {
        switch event {
        case .textRun(let run):
            return run.y
        case .ruby(let ruby):
            return min(ruby.baseY, ruby.rubyY)
        case .inlineAtom(let atom):
            return atom.y
        case .image(let image):
            return image.y
        }
    }
}

public struct KumiNativeFixtureSmokeResult {
    public let layoutPassCount: Int
    public let drawVisibleCallCount: Int
    public let hostShapeRunCount: Int
    public let textRunCount: Int
    public let rubyCount: Int
    public let inlineAtomCount: Int
    public let imageCount: Int
    public let visiblePayloadSourceMatchCount: Int
    public let visiblePayloadSourceMismatchCount: Int
    public let layoutFreed: Bool
    public let hasExpectedFixtureTexts: Bool
    public let hasExpectedFixtureGeometry: Bool
    public let hasExpectedFixtureStyles: Bool
    public let hasExpectedFixtureSourceMapping: Bool

    public var hasVisiblePayloadSourceMapping: Bool {
        visiblePayloadSourceMatchCount > 0 && visiblePayloadSourceMismatchCount == 0
    }

    public var hasSingleVisibleDrawPass: Bool {
        layoutPassCount == 1 && drawVisibleCallCount == 1
    }

    public var hasHostShaperCallbacks: Bool {
        hostShapeRunCount > 0
    }

    public var hasExpectedFixturePayloads: Bool {
        hasSingleVisibleDrawPass &&
            hasHostShaperCallbacks &&
            textRunCount > 0 && rubyCount > 0 && inlineAtomCount > 0 && imageCount > 0 &&
            hasVisiblePayloadSourceMapping &&
            layoutFreed && hasExpectedFixtureTexts && hasExpectedFixtureGeometry &&
            hasExpectedFixtureStyles && hasExpectedFixtureSourceMapping
    }
}

public struct KumiNativeScrollSmokeResult {
    public let frameCount: Int
    public let layoutPassCount: Int
    public let drawVisibleCallCount: Int
    public let hostShapeRunCount: Int
    public let visibleFrameCount: Int
    public let visibleChunkFrameCount: Int
    public let textRunFrameCount: Int
    public let rubyFrameCount: Int
    public let inlineAtomFrameCount: Int
    public let imageFrameCount: Int
    public let visibleChunkCount: Int
    public let visibleBufferResizeCount: Int
    public let visibleChunkIndexSpan: Int
    public let drawEventYSpan: Float
    public let visiblePayloadSliceFrameCount: Int
    public let visiblePayloadSliceCount: Int
    public let visiblePayloadSourceMatchCount: Int
    public let visiblePayloadSourceMismatchCount: Int
    public let contentHeight: Float
    public let viewportHeight: Float
    public let lastViewportY: Float
    public let textRunCount: Int
    public let rubyCount: Int
    public let inlineAtomCount: Int
    public let imageCount: Int
    public let layoutFreed: Bool
    public let hasExpectedFixtureTexts: Bool
    public let hasExpectedFixtureGeometry: Bool
    public let hasExpectedFixtureStyles: Bool
    public let hasExpectedFixtureSourceMapping: Bool

    public var hasMultiFrameVisiblePayloads: Bool {
        visibleFrameCount >= min(frameCount, 2)
    }

    public var hasMultiFrameVisibleChunks: Bool {
        visibleChunkFrameCount >= min(frameCount, 2)
    }

    public var hasStableVisibleBuffer: Bool {
        visibleBufferResizeCount == 0
    }

    public var hasScrolledVisibleChunkRange: Bool {
        visibleChunkIndexSpan > 0
    }

    public var hasScrolledDrawEventRange: Bool {
        drawEventYSpan > viewportHeight
    }

    public var hasVisibleChunkPayloadSlices: Bool {
        visiblePayloadSliceCount > 0 && visiblePayloadSliceFrameCount >= min(frameCount, 2)
    }

    public var hasVisiblePayloadSourceMapping: Bool {
        visiblePayloadSourceMatchCount > 0 && visiblePayloadSourceMismatchCount == 0
    }

    public var hasRetainedLayoutAcrossScrollFrames: Bool {
        layoutPassCount == 1 && drawVisibleCallCount == frameCount
    }

    public var hasHostShaperCallbacks: Bool {
        hostShapeRunCount > 0
    }

    public var hasMultiFrameFixturePayloads: Bool {
        let minimumFrames = min(frameCount, 2)
        return textRunFrameCount >= minimumFrames &&
            rubyFrameCount >= minimumFrames &&
            inlineAtomFrameCount >= minimumFrames &&
            imageFrameCount >= minimumFrames
    }

    public var hasScrollableContent: Bool {
        contentHeight > viewportHeight
    }

    public var hasFullScrollRange: Bool {
        lastViewportY + viewportHeight <= contentHeight
    }

    public var hasExpectedFixturePayloads: Bool {
        frameCount > 0 && visibleChunkCount > 0 &&
            hasRetainedLayoutAcrossScrollFrames &&
            hasHostShaperCallbacks &&
            textRunCount > 0 && rubyCount > 0 && inlineAtomCount > 0 && imageCount > 0 &&
            hasMultiFrameVisibleChunks && hasStableVisibleBuffer &&
            hasScrolledVisibleChunkRange && hasScrolledDrawEventRange &&
            hasVisibleChunkPayloadSlices &&
            hasVisiblePayloadSourceMapping &&
            hasMultiFrameVisiblePayloads && hasMultiFrameFixturePayloads &&
            hasScrollableContent && hasFullScrollRange &&
            layoutFreed && hasExpectedFixtureTexts && hasExpectedFixtureGeometry &&
            hasExpectedFixtureStyles && hasExpectedFixtureSourceMapping
    }
}

public struct KumiNativeSourceFormat: Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let plainText = KumiNativeSourceFormat(rawValue: UInt32(KUMI_SOURCE_FORMAT_PLAIN_TEXT))
    public static let markdown = KumiNativeSourceFormat(rawValue: UInt32(KUMI_SOURCE_FORMAT_MARKDOWN))
    public static let xhtml = KumiNativeSourceFormat(rawValue: UInt32(KUMI_SOURCE_FORMAT_XHTML))
}

public final class KumiNativeRendererSample {
    public static let sampleXhtmlFixture = """
    <html><body><p>本文<ruby>漢<rt>かん</rt></ruby><span data-kumi-tcy="true">12</span><a data-kumi-noteref="note-1">※</a><img src="inline.png" width="24" height="24" alt="挿絵"/></p></body></html>
    """
    public static let sampleXhtmlParagraph = """
    <p>本文<ruby>漢<rt>かん</rt></ruby><span data-kumi-tcy="true">12</span><a data-kumi-noteref="note-1">※</a><img src="inline.png" width="24" height="24" alt="挿絵"/></p>
    """
    public static let verticalXhtmlFixture = """
    <html><body style="writing-mode: vertical-rl"><p>縦書き本文A。<ruby>漢<rt>かん</rt></ruby><span data-kumi-tcy="true">12</span>日本語組版のページを読む。</p></body></html>
    """

    public static func longXhtmlFixture(repetitions: Int = 64) -> String {
        let count = max(repetitions, 1)
        let body = Array(repeating: sampleXhtmlParagraph, count: count).joined()
        return "<html><body>\(body)</body></html>"
    }

    private struct DecodedTextRecord {
        let text: String
        let fontFamily: String
    }

    private struct DecodedLayoutCache {
        let textRuns: [DecodedTextRecord]
        let ruby: [DecodedTextRecord]
        let inlineAtoms: [DecodedTextRecord]
        let accessibilityLabels: [String]
        let actions: [UInt64: KumiNativeValidatedAction]
        let payloadDrawCounts: [Int]
    }

    private(set) var leftOverflow: Float = 0
    private var layout: KumiNativeLayout?
    private var decodedLayoutCache: DecodedLayoutCache?
    private var visibleBuffer: [KumiVisibleChunkRecord]
    public private(set) var visibleBufferResizeCount = 0
    public private(set) var visibleAccessibilityQueryCount = 0
    public private(set) var lastVisibleChunkStartIndex = -1
    public private(set) var lastVisibleChunkEndIndex = -1
    public private(set) var lastVisiblePayloadSliceCount = 0
    public private(set) var lastVisiblePayloadSourceMatchCount = 0
    public private(set) var lastVisiblePayloadSourceMismatchCount = 0
    public private(set) var lastLayoutHostShapeRunCount = 0

#if KUMI_NATIVE_PROFILE
    public private(set) var profileHostShaperInvocationCount: UInt64 = 0

    public var profileVisibleBufferResizeCount: UInt64 {
        UInt64(visibleBufferResizeCount)
    }
#endif

    public init(maxVisibleChunks: Int = 256) {
        self.visibleBuffer = Array(repeating: KumiVisibleChunkRecord(), count: maxVisibleChunks)
    }

    deinit {
        freeLayout()
    }

    public func layoutPlainText(_ text: String, viewportWidth: Float, viewportHeight: Float) throws {
        try layoutSource(text, format: .plainText, viewportWidth: viewportWidth, viewportHeight: viewportHeight)
    }

    public func layoutXhtml(_ text: String, viewportWidth: Float, viewportHeight: Float) throws {
        try layoutSource(text, format: .xhtml, viewportWidth: viewportWidth, viewportHeight: viewportHeight)
    }

    public func smokeVisibleXhtmlFixture(
        viewportWidth: Float = 360,
        viewportHeight: Float = 720
    ) throws -> KumiNativeFixtureSmokeResult {
        let sink = try recordVisibleXhtmlFixture(
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight
        )
        return KumiNativeFixtureSmokeResult(
            layoutPassCount: 1,
            drawVisibleCallCount: 1,
            hostShapeRunCount: lastLayoutHostShapeRunCount,
            textRunCount: sink.textRunCount,
            rubyCount: sink.rubyCount,
            inlineAtomCount: sink.inlineAtomCount,
            imageCount: sink.imageCount,
            visiblePayloadSourceMatchCount: lastVisiblePayloadSourceMatchCount,
            visiblePayloadSourceMismatchCount: lastVisiblePayloadSourceMismatchCount,
            layoutFreed: layout == nil,
            hasExpectedFixtureTexts: sink.hasExpectedFixtureTexts,
            hasExpectedFixtureGeometry: sink.hasExpectedFixtureGeometry,
            hasExpectedFixtureStyles: sink.hasExpectedFixtureStyles,
            hasExpectedFixtureSourceMapping: sink.hasExpectedFixtureSourceMapping
        )
    }

    public func recordVisibleXhtmlFixture(
        viewportWidth: Float = 360,
        viewportHeight: Float = 720
    ) throws -> KumiNativeRecordingDrawSink {
        try layoutXhtml(
            Self.sampleXhtmlFixture,
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight
        )
        let sink = KumiNativeRecordingDrawSink()
        defer {
            freeLayout()
        }
        _ = try drawVisible(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight,
            into: sink
        )
        return sink
    }

    public func recordVisibleVerticalXhtmlFixture(
        viewportWidth: Float = 360,
        viewportHeight: Float = 720
    ) throws -> KumiNativeRecordingDrawSink {
        try layoutXhtml(
            Self.verticalXhtmlFixture,
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight
        )
        let sink = KumiNativeRecordingDrawSink()
        defer {
            freeLayout()
        }
        _ = try drawVisible(
            viewportX: 0,
            viewportY: 0,
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight,
            into: sink
        )
        return sink
    }

    public func smokeScrollingXhtmlFixture(
        repetitions: Int = 32,
        frameCount: Int = 8,
        viewportWidth: Float = 360,
        viewportHeight: Float = 720,
        viewportStep: Float = 540
    ) throws -> KumiNativeScrollSmokeResult {
        let frames = max(frameCount, 1)
        try layoutXhtml(
            Self.longXhtmlFixture(repetitions: repetitions),
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight
        )
        let sink = KumiNativeRecordingDrawSink()
        var visibleFrameCount = 0
        var visibleChunkFrameCount = 0
        var visibleChunkCount = 0
        var textRunFrameCount = 0
        var rubyFrameCount = 0
        var inlineAtomFrameCount = 0
        var imageFrameCount = 0
        var visiblePayloadSliceFrameCount = 0
        var visiblePayloadSliceCount = 0
        var visiblePayloadSourceMatchCount = 0
        var visiblePayloadSourceMismatchCount = 0
        var minVisibleChunkIndex: Int?
        var maxVisibleChunkIndex: Int?
        let visibleBufferResizeCountBeforeScroll = visibleBufferResizeCount
        let measuredContentHeight = contentHeight
        let maximumViewportY = max(measuredContentHeight - viewportHeight, 0)
        let requestedLastViewportY = Float(frames - 1) * viewportStep
        let lastViewportY = min(requestedLastViewportY, maximumViewportY)
        var didFreeLayout = false
        defer {
            if !didFreeLayout {
                freeLayout()
            }
        }
        for frame in 0..<frames {
            let eventCountBeforeFrame = sink.events.count
            let textRunCountBeforeFrame = sink.textRunCount
            let rubyCountBeforeFrame = sink.rubyCount
            let inlineAtomCountBeforeFrame = sink.inlineAtomCount
            let imageCountBeforeFrame = sink.imageCount
            let viewportY = frames == 1
                ? 0
                : lastViewportY * Float(frame) / Float(frames - 1)
            let frameVisibleChunkCount = try drawVisible(
                viewportX: 0,
                viewportY: viewportY,
                viewportWidth: viewportWidth,
                viewportHeight: viewportHeight,
                into: sink
            )
            visibleChunkCount += frameVisibleChunkCount
            if frameVisibleChunkCount > 0 {
                visibleChunkFrameCount += 1
                minVisibleChunkIndex = min(minVisibleChunkIndex ?? lastVisibleChunkStartIndex, lastVisibleChunkStartIndex)
                maxVisibleChunkIndex = max(maxVisibleChunkIndex ?? lastVisibleChunkEndIndex, lastVisibleChunkEndIndex)
            }
            visiblePayloadSliceCount += lastVisiblePayloadSliceCount
            if lastVisiblePayloadSliceCount > 0 {
                visiblePayloadSliceFrameCount += 1
            }
            visiblePayloadSourceMatchCount += lastVisiblePayloadSourceMatchCount
            visiblePayloadSourceMismatchCount += lastVisiblePayloadSourceMismatchCount
            if sink.events.count > eventCountBeforeFrame {
                visibleFrameCount += 1
            }
            if sink.textRunCount > textRunCountBeforeFrame {
                textRunFrameCount += 1
            }
            if sink.rubyCount > rubyCountBeforeFrame {
                rubyFrameCount += 1
            }
            if sink.inlineAtomCount > inlineAtomCountBeforeFrame {
                inlineAtomFrameCount += 1
            }
            if sink.imageCount > imageCountBeforeFrame {
                imageFrameCount += 1
            }
        }
        freeLayout()
        didFreeLayout = true
        return KumiNativeScrollSmokeResult(
            frameCount: frames,
            layoutPassCount: 1,
            drawVisibleCallCount: frames,
            hostShapeRunCount: lastLayoutHostShapeRunCount,
            visibleFrameCount: visibleFrameCount,
            visibleChunkFrameCount: visibleChunkFrameCount,
            textRunFrameCount: textRunFrameCount,
            rubyFrameCount: rubyFrameCount,
            inlineAtomFrameCount: inlineAtomFrameCount,
            imageFrameCount: imageFrameCount,
            visibleChunkCount: visibleChunkCount,
            visibleBufferResizeCount: visibleBufferResizeCount - visibleBufferResizeCountBeforeScroll,
            visibleChunkIndexSpan: (maxVisibleChunkIndex ?? 0) - (minVisibleChunkIndex ?? 0),
            drawEventYSpan: sink.drawEventYSpan,
            visiblePayloadSliceFrameCount: visiblePayloadSliceFrameCount,
            visiblePayloadSliceCount: visiblePayloadSliceCount,
            visiblePayloadSourceMatchCount: visiblePayloadSourceMatchCount,
            visiblePayloadSourceMismatchCount: visiblePayloadSourceMismatchCount,
            contentHeight: measuredContentHeight,
            viewportHeight: viewportHeight,
            lastViewportY: lastViewportY,
            textRunCount: sink.textRunCount,
            rubyCount: sink.rubyCount,
            inlineAtomCount: sink.inlineAtomCount,
            imageCount: sink.imageCount,
            layoutFreed: layout == nil,
            hasExpectedFixtureTexts: sink.hasExpectedFixtureTexts,
            hasExpectedFixtureGeometry: sink.hasExpectedFixtureGeometry,
            hasExpectedFixtureStyles: sink.hasExpectedFixtureStyles,
            hasExpectedFixtureSourceMapping: sink.hasExpectedFixtureSourceMapping
        )
    }

    public func layoutSource(
        _ text: String,
        format: KumiNativeSourceFormat,
        viewportWidth: Float,
        viewportHeight: Float
    ) throws {
        try validateAbiVersion()
        freeLayout()
        var bytes = Array(text.utf8)
        // 背景で別の章を計測しても、同期コールバックの回数が混ざらないようにする。
        var calls = 0
        let result = withUnsafeMutablePointer(to: &calls) { counter in
            bytes.withUnsafeMutableBufferPointer { buffer in
                kumi_layout_native_with_shaper(
                    format.rawValue, buffer.baseAddress, buffer.count, viewportWidth, viewportHeight,
                    KumiHostShaper(shape_run: nativeShapeRun, user_data: counter)
                )
            }
        }
        lastLayoutHostShapeRunCount = calls
#if KUMI_NATIVE_PROFILE
        profileHostShaperInvocationCount += UInt64(calls)
#endif
        guard result.error_code == UInt32(KUMI_FFI_OK) else {
            throw KumiNativeRendererError.layoutFailed(result.error_code)
        }
        do {
            let decoded = try Self.decodeLayout(result)
            layout = result
            decodedLayoutCache = decoded
            // 縦書きの続きは負の X 座標に並ぶ。スクロールのたびに全チャンクを走査しない。
            for index in 0..<result.chunks.len {
                leftOverflow = max(leftOverflow, -result.chunks.records[index].x)
            }
        } catch {
            kumi_native_layout_free(result)
            throw error
        }
    }

    /// 描画結果を作らず、章のページ境界だけを本文と同じ採寸で求める。
    /// 戻り値は呼び出し側が kumi_page_layout_free で一度だけ解放する。
    func layoutPages(_ text: String, format: KumiNativeSourceFormat, width: Float, height: Float) throws -> KumiPageLayout {
        try validateAbiVersion()
        let bytes = Array(text.utf8)
        var calls = 0
        let result = withUnsafeMutablePointer(to: &calls) { counter in
            bytes.withUnsafeBufferPointer { buffer in
                kumi_layout_pages_with_shaper(
                    format.rawValue, buffer.baseAddress, buffer.count, width, height,
                    KumiHostShaper(shape_run: nativeShapeRun, user_data: counter)
                )
            }
        }
        guard result.error_code == UInt32(KUMI_FFI_OK) else {
            throw KumiNativeRendererError.layoutFailed(result.error_code)
        }
        return result
    }

    public func validateAbiVersion() throws {
        let expected = UInt32(KUMI_FFI_ABI_VERSION)
        let actual = kumi_ffi_abi_version()
        guard actual == expected else {
            throw KumiNativeRendererError.abiVersionMismatch(expected: expected, actual: actual)
        }
    }

    func visitSelectionRuns(_ visit: (UInt32, UInt32, String, CGRect, Bool) -> Void) {
        guard let layout, let decoded = decodedLayoutCache else { return }
        for (index, text) in decoded.textRuns.enumerated() {
            let r = layout.text_runs.runs[index]
            visit(r.source_start, r.source_end, text.text,
                  CGRect(x: CGFloat(r.x), y: CGFloat(r.y), width: CGFloat(r.width), height: CGFloat(r.height)),
                  r.writing_mode == UInt32(KUMI_WRITING_MODE_VERTICAL_RL))
        }
        for (index, text) in decoded.inlineAtoms.enumerated() {
            let r = layout.inline_atoms.records[index]
            // リスト記号の原文範囲は項目全体を含む。選択に混ぜると項目間の改行を読み飛ばす。
            guard r.kind != UInt32(KUMI_INLINE_ATOM_LIST_MARKER) else { continue }
            visit(r.source_start, r.source_end, text.text,
                  CGRect(x: CGFloat(r.x), y: CGFloat(r.y), width: CGFloat(r.width), height: CGFloat(r.height)),
                  r.writing_mode == UInt32(KUMI_WRITING_MODE_VERTICAL_RL))
        }
    }

    // リンクの操作範囲は全行で共通なので、読書位置には描画単位の原文範囲を使う。
    // 保存と復元を明示的に要求されたときだけ、既存の描画レコードを直接参照する。
    func readingAnchor(in box: CGRect, at offset: UInt32?) -> (start: UInt32, rect: CGRect)? {
        guard let layout else { return nil }
        var best: (start: UInt32, rect: CGRect)?
        func consider(_ start: UInt32, _ x: Float, _ y: Float, _ width: Float, _ height: Float) {
            let rect = CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height))
            if let offset {
                guard start <= offset else { return }
                if let best, start <= best.start { return }
            } else {
                guard box.intersects(rect) else { return }
                if let best, start >= best.start { return }
            }
            best = (start, rect)
        }
        for item in UnsafeBufferPointer(start: layout.text_runs.runs, count: layout.text_runs.len) {
            consider(item.source_start, item.x, item.y, item.width, item.height)
        }
        for item in UnsafeBufferPointer(start: layout.inline_atoms.records, count: layout.inline_atoms.len) {
            consider(item.source_start, item.x, item.y, item.width, item.height)
        }
        for item in UnsafeBufferPointer(start: layout.images.images, count: layout.images.len) {
            consider(item.source_start, item.x, item.y, item.width, item.height)
        }
        return best
    }

    var contentWidth: Float {
        guard let current = layout, current.chunks.len > 0 else { return 0 }
        let chunks = current.chunks
        var left = chunks.records[0].x
        var right = left + chunks.records[0].width
        for i in 1..<chunks.len {
            left = min(left, chunks.records[i].x)
            right = max(right, chunks.records[i].x + chunks.records[i].width)
        }
        return right - left
    }

    public var contentHeight: Float {
        guard let current = layout, current.chunks.len > 0 else {
            return 0
        }
        let last = current.chunks.records.advanced(by: current.chunks.len - 1).pointee
        return last.y + last.height
    }

    internal var hasLayout: Bool {
        layout != nil && decodedLayoutCache != nil
    }

    internal func action(
        at point: CGPoint,
        viewport: CGRect,
        sourceGeneration: UInt64,
        layoutGeneration: UInt64
    ) throws -> KumiNativeResolvedAction? {
        guard let current = layout, let decoded = decodedLayoutCache else {
            return nil
        }
        let visibleCount = try writeVisibleRecords(
            layout: current,
            viewportX: Float(viewport.origin.x),
            viewportY: Float(viewport.origin.y),
            viewportWidth: Float(viewport.width),
            viewportHeight: Float(viewport.height)
        )
        var records: [KumiNativeHitTestRecord] = []
        for visible in visibleBuffer.prefix(visibleCount) {
            let (payload, _) = try Self.payload(for: visible, layout: current)
            guard validateNativeRecordSpan(KumiNativeRecordSpan(
                offset: payload.hit_region_offset,
                length: payload.hit_region_len,
                total: current.hit_regions.len
            )) else {
                throw KumiNativeRendererError.invalidVisibleRecord
            }
            for relative in 0..<payload.hit_region_len {
                let index = payload.hit_region_offset + relative
                let record = current.hit_regions.records.advanced(by: Int(index)).pointee
                records.append(KumiNativeHitTestRecord(
                    aggregateIndex: Int(index),
                    kind: record.kind,
                    sectionId: record.section_id,
                    sourceStart: record.source_start,
                    sourceEnd: record.source_end,
                    rect: CGRect(
                        x: CGFloat(record.x),
                        y: CGFloat(record.y),
                        width: CGFloat(record.width),
                        height: CGFloat(record.height)
                    ),
                    actionId: record.action_id,
                    actionKind: record.action_kind
                ))
            }
        }
        guard let selected = selectKumiNativeActionCandidate(
            at: point,
            records: records,
            actions: decoded.actions
        ) else {
            return nil
        }
        let validated = selected.action
        let copiedAction = KumiNativeAction(
            sourceGeneration: sourceGeneration,
            documentVersion: current.document_version,
            actionId: selected.actionId,
            sectionId: validated.sectionId,
            sourceStart: validated.sourceStart,
            sourceEnd: validated.sourceEnd,
            kind: validated.kind
        )
        return KumiNativeResolvedAction(
            action: copiedAction,
            layoutGeneration: layoutGeneration
        )
    }

    private func writeVisibleRecords(
        layout current: KumiNativeLayout,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float
    ) throws -> Int {
        var requiredCount = 0
        var errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
            kumi_visible_chunks_write_records(
                current.chunks.records,
                current.chunks.len,
                viewportX,
                viewportY,
                viewportWidth,
                viewportHeight,
                visible.baseAddress,
                visible.count,
                &requiredCount
            )
        }
        if errorCode == UInt32(KUMI_FFI_ERROR_BUFFER_TOO_SMALL) {
            guard requiredCount >= 0, requiredCount <= current.chunks.len else {
                throw KumiNativeRendererError.invalidVisibleRecord
            }
            visibleBuffer = Array(repeating: KumiVisibleChunkRecord(), count: requiredCount)
            visibleBufferResizeCount += 1
            errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
                kumi_visible_chunks_write_records(
                    current.chunks.records,
                    current.chunks.len,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    visible.baseAddress,
                    visible.count,
                    &requiredCount
                )
            }
        }
        guard errorCode == UInt32(KUMI_FFI_OK) else {
            throw KumiNativeRendererError.visibleQueryFailed(errorCode)
        }
        guard requiredCount >= 0,
              requiredCount <= current.chunks.len,
              requiredCount <= visibleBuffer.count else {
            throw KumiNativeRendererError.invalidVisibleRecord
        }
        return requiredCount
    }

    public func drawVisible(
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        into sink: KumiNativeDrawSink
    ) throws -> Int {
        guard let current = layout, let decoded = decodedLayoutCache else {
            return 0
        }

        var requiredCount = 0
#if KUMI_NATIVE_PROFILE
        var errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
            let firstLookupStartNs = KumiNativeProfileClock.nowNanoseconds()
            let firstErrorCode = kumi_visible_chunks_write_records(
                current.chunks.records,
                current.chunks.len,
                viewportX,
                viewportY,
                viewportWidth,
                viewportHeight,
                visible.baseAddress,
                visible.count,
                &requiredCount
            )
            let firstLookupEndNs = KumiNativeProfileClock.nowNanoseconds()
            KumiNativeProfileProbe.recordVisibleLookup(
                startNs: firstLookupStartNs,
                endNs: firstLookupEndNs
            )
            return firstErrorCode
        }
#else
        var errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
            kumi_visible_chunks_write_records(
                current.chunks.records,
                current.chunks.len,
                viewportX,
                viewportY,
                viewportWidth,
                viewportHeight,
                visible.baseAddress,
                visible.count,
                &requiredCount
            )
        }
#endif
        if errorCode == UInt32(KUMI_FFI_ERROR_BUFFER_TOO_SMALL) {
            guard requiredCount >= 0, requiredCount <= current.chunks.len else {
                throw KumiNativeRendererError.invalidVisibleRecord
            }
            visibleBuffer = Array(repeating: KumiVisibleChunkRecord(), count: requiredCount)
            visibleBufferResizeCount += 1
#if KUMI_NATIVE_PROFILE
            errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
                let retryLookupStartNs = KumiNativeProfileClock.nowNanoseconds()
                let retryErrorCode = kumi_visible_chunks_write_records(
                    current.chunks.records,
                    current.chunks.len,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    visible.baseAddress,
                    visible.count,
                    &requiredCount
                )
                let retryLookupEndNs = KumiNativeProfileClock.nowNanoseconds()
                KumiNativeProfileProbe.recordVisibleLookup(
                    startNs: retryLookupStartNs,
                    endNs: retryLookupEndNs
                )
                return retryErrorCode
            }
#else
            errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
                kumi_visible_chunks_write_records(
                    current.chunks.records,
                    current.chunks.len,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    visible.baseAddress,
                    visible.count,
                    &requiredCount
                )
            }
#endif
        }
        guard errorCode == UInt32(KUMI_FFI_OK) else {
            throw KumiNativeRendererError.visibleQueryFailed(errorCode)
        }
        guard requiredCount >= 0,
              requiredCount <= current.chunks.len,
              requiredCount <= visibleBuffer.count else {
            throw KumiNativeRendererError.invalidVisibleRecord
        }
        for visible in visibleBuffer.prefix(requiredCount) {
            _ = try Self.payload(for: visible, layout: current)
        }

        if requiredCount > 0 {
            lastVisibleChunkStartIndex = Int(visibleBuffer[0].chunk_index)
            lastVisibleChunkEndIndex = Int(visibleBuffer[requiredCount - 1].chunk_index)
        } else {
            lastVisibleChunkStartIndex = -1
            lastVisibleChunkEndIndex = -1
        }
        lastVisiblePayloadSliceCount = 0
        lastVisiblePayloadSourceMatchCount = 0
        lastVisiblePayloadSourceMismatchCount = 0

        for visible in visibleBuffer.prefix(requiredCount) {
            let (payload, payloadIndex) = try Self.payload(
                for: visible,
                layout: current
            )
            let drawCount = decoded.payloadDrawCounts[payloadIndex]
            guard drawCount <= Int.max - lastVisiblePayloadSliceCount else {
                throw KumiNativeRendererError.invalidVisibleRecord
            }
            lastVisiblePayloadSliceCount += drawCount
            lastVisiblePayloadSourceMatchCount += 1
            drawTextRuns(payload: payload, layout: current, decoded: decoded, into: sink)
            drawRuby(payload: payload, layout: current, decoded: decoded, into: sink)
            drawInlineAtoms(payload: payload, layout: current, decoded: decoded, into: sink)
            drawImages(payload: payload, layout: current, into: sink)
        }
        return requiredCount
    }

    public func visibleAccessibilityItems(
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sourceGeneration: UInt64 = 0
    ) throws -> [KumiNativeAccessibilityItem] {
        visibleAccessibilityQueryCount += 1
        guard let current = layout, let decoded = decodedLayoutCache else {
            return []
        }

        var requiredCount = 0
        var errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
            kumi_visible_chunks_write_records(
                current.chunks.records,
                current.chunks.len,
                viewportX,
                viewportY,
                viewportWidth,
                viewportHeight,
                visible.baseAddress,
                visible.count,
                &requiredCount
            )
        }
        if errorCode == UInt32(KUMI_FFI_ERROR_BUFFER_TOO_SMALL) {
            guard requiredCount >= 0, requiredCount <= current.chunks.len else {
                throw KumiNativeRendererError.invalidVisibleRecord
            }
            visibleBuffer = Array(repeating: KumiVisibleChunkRecord(), count: requiredCount)
            visibleBufferResizeCount += 1
            errorCode = visibleBuffer.withUnsafeMutableBufferPointer { visible in
                kumi_visible_chunks_write_records(
                    current.chunks.records,
                    current.chunks.len,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    visible.baseAddress,
                    visible.count,
                    &requiredCount
                )
            }
        }
        guard errorCode == UInt32(KUMI_FFI_OK) else {
            throw KumiNativeRendererError.visibleQueryFailed(errorCode)
        }
        guard requiredCount >= 0,
              requiredCount <= current.chunks.len,
              requiredCount <= visibleBuffer.count else {
            throw KumiNativeRendererError.invalidVisibleRecord
        }

        var items: [KumiNativeAccessibilityItem] = []
        for visible in visibleBuffer.prefix(requiredCount) {
            let (payload, _) = try Self.payload(for: visible, layout: current)
            for relative in 0..<payload.accessibility_len {
                let index = payload.accessibility_offset + relative
                let record = current.accessibility.records.advanced(by: Int(index)).pointee
                let action = decoded.actions[record.action_id].map { validated in
                    KumiNativeAction(
                        sourceGeneration: sourceGeneration,
                        documentVersion: current.document_version,
                        actionId: record.action_id,
                        sectionId: validated.sectionId,
                        sourceStart: validated.sourceStart,
                        sourceEnd: validated.sourceEnd,
                        kind: validated.kind
                    )
                }
                items.append(KumiNativeAccessibilityItem(
                    recordIndex: Int(index),
                    sectionId: record.section_id,
                    chunkId: record.chunk_id,
                    rangeIndex: record.range_index,
                    rectIndex: record.rect_index,
                    role: record.role,
                    sourceStart: record.source_start,
                    sourceEnd: record.source_end,
                    label: decoded.accessibilityLabels[Int(index)],
                    x: record.x,
                    y: record.y,
                    width: record.width,
                    height: record.height,
                    action: action
                ))
            }
        }
        return items
    }

    public func freeLayout() {
        leftOverflow = 0
        decodedLayoutCache = nil
        if let current = layout {
            kumi_native_layout_free(current)
            layout = nil
        }
    }

    private func drawTextRuns(
        payload: KumiChunkPayloadRecord,
        layout: KumiNativeLayout,
        decoded: DecodedLayoutCache,
        into sink: KumiNativeDrawSink
    ) {
        for relative in 0..<payload.text_run_len {
            let index = payload.text_run_offset + relative
            let record = layout.text_runs.runs.advanced(by: Int(index)).pointee
            let decodedRecord = decoded.textRuns[Int(index)]
            sink.drawTextRun(KumiDrawTextRun(
                sectionId: record.section_id,
                chunkId: record.chunk_id,
                text: decodedRecord.text,
                fontFamily: decodedRecord.fontFamily,
                x: record.x,
                y: record.y,
                width: record.width,
                height: record.height,
                baseline: record.baseline,
                fontSize: record.font_size,
                fontWeight: record.font_weight,
                lineHeight: record.line_height,
                colorRgba: record.color_rgba,
                writingMode: record.writing_mode
            ))
        }
    }

    private func drawRuby(
        payload: KumiChunkPayloadRecord,
        layout: KumiNativeLayout,
        decoded: DecodedLayoutCache,
        into sink: KumiNativeDrawSink
    ) {
        for relative in 0..<payload.ruby_len {
            let index = payload.ruby_offset + relative
            let record = layout.ruby.records.advanced(by: Int(index)).pointee
            let decodedRecord = decoded.ruby[Int(index)]
            sink.drawRuby(KumiDrawRuby(
                sectionId: record.section_id,
                chunkId: record.chunk_id,
                text: decodedRecord.text,
                fontFamily: decodedRecord.fontFamily,
                baseX: record.base_x,
                baseY: record.base_y,
                baseWidth: record.base_width,
                baseHeight: record.base_height,
                rubyX: record.ruby_x,
                rubyY: record.ruby_y,
                rubyWidth: record.ruby_width,
                rubyHeight: record.ruby_height,
                fontSize: record.font_size,
                fontWeight: record.font_weight,
                lineHeight: record.line_height,
                colorRgba: record.color_rgba,
                writingMode: record.writing_mode
            ))
        }
    }

    private func drawInlineAtoms(
        payload: KumiChunkPayloadRecord,
        layout: KumiNativeLayout,
        decoded: DecodedLayoutCache,
        into sink: KumiNativeDrawSink
    ) {
        for relative in 0..<payload.inline_atom_len {
            let index = payload.inline_atom_offset + relative
            let record = layout.inline_atoms.records.advanced(by: Int(index)).pointee
            let decodedRecord = decoded.inlineAtoms[Int(index)]
            sink.drawInlineAtom(KumiDrawInlineAtom(
                sectionId: record.section_id,
                chunkId: record.chunk_id,
                kind: record.kind,
                text: decodedRecord.text,
                fontFamily: decodedRecord.fontFamily,
                x: record.x,
                y: record.y,
                width: record.width,
                height: record.height,
                fontSize: record.font_size,
                fontWeight: record.font_weight,
                lineHeight: record.line_height,
                colorRgba: record.color_rgba,
                writingMode: record.writing_mode
            ))
        }
    }

    private func drawImages(payload: KumiChunkPayloadRecord, layout: KumiNativeLayout, into sink: KumiNativeDrawSink) {
        for relative in 0..<payload.image_len {
            let index = payload.image_offset + relative
            let record = layout.images.images.advanced(by: Int(index)).pointee
            sink.drawImage(KumiDrawImage(
                sectionId: record.section_id,
                chunkId: record.chunk_id,
                assetId: record.asset_id,
                x: record.x,
                y: record.y,
                width: record.width,
                height: record.height,
                intrinsicWidth: record.intrinsic_width,
                intrinsicHeight: record.intrinsic_height
            ))
        }
    }

    private static func decodeLayout(_ layout: KumiNativeLayout) throws -> DecodedLayoutCache {
        let payloadDrawCounts = try validateLayoutStructure(layout)

        var textRuns: [DecodedTextRecord] = []
        textRuns.reserveCapacity(layout.text_runs.len)
        for index in 0..<layout.text_runs.len {
            let record = layout.text_runs.runs.advanced(by: index).pointee
            textRuns.append(DecodedTextRecord(
                text: try strictString(
                    from: layout.text_runs.text_ptr,
                    bufferLength: layout.text_runs.text_len,
                    offset: record.text_offset,
                    length: record.text_len
                ),
                fontFamily: try strictString(
                    from: layout.text_runs.font_family_ptr,
                    bufferLength: layout.text_runs.font_family_len,
                    offset: record.font_family_offset,
                    length: record.font_family_len
                )
            ))
        }

        var ruby: [DecodedTextRecord] = []
        ruby.reserveCapacity(layout.ruby.len)
        for index in 0..<layout.ruby.len {
            let record = layout.ruby.records.advanced(by: index).pointee
            ruby.append(DecodedTextRecord(
                text: try strictString(
                    from: layout.ruby.text_ptr,
                    bufferLength: layout.ruby.text_len,
                    offset: record.text_offset,
                    length: record.text_len
                ),
                fontFamily: try strictString(
                    from: layout.ruby.font_family_ptr,
                    bufferLength: layout.ruby.font_family_len,
                    offset: record.font_family_offset,
                    length: record.font_family_len
                )
            ))
        }

        var inlineAtoms: [DecodedTextRecord] = []
        inlineAtoms.reserveCapacity(layout.inline_atoms.len)
        for index in 0..<layout.inline_atoms.len {
            let record = layout.inline_atoms.records.advanced(by: index).pointee
            inlineAtoms.append(DecodedTextRecord(
                text: try strictString(
                    from: layout.inline_atoms.text_ptr,
                    bufferLength: layout.inline_atoms.text_len,
                    offset: record.text_offset,
                    length: record.text_len
                ),
                fontFamily: try strictString(
                    from: layout.inline_atoms.font_family_ptr,
                    bufferLength: layout.inline_atoms.font_family_len,
                    offset: record.font_family_offset,
                    length: record.font_family_len
                )
            ))
        }

        var accessibilityLabels: [String] = []
        accessibilityLabels.reserveCapacity(layout.accessibility.len)
        var actionRecords: [KumiNativeCopiedActionRecord] = []
        actionRecords.reserveCapacity(layout.hit_regions.len + layout.accessibility.len)
        for index in 0..<layout.accessibility.len {
            let record = layout.accessibility.records.advanced(by: index).pointee
            accessibilityLabels.append(try strictString(
                from: layout.accessibility.label_ptr,
                bufferLength: layout.accessibility.label_len,
                offset: record.label_offset,
                length: record.label_len
            ))
            actionRecords.append(KumiNativeCopiedActionRecord(
                actionId: record.action_id,
                actionKind: record.action_kind,
                actionOffset: record.action_offset,
                actionLength: record.action_len,
                sectionId: record.section_id,
                sourceStart: record.source_start,
                sourceEnd: record.source_end,
                semantic: .accessibility(record.role),
                storage: .accessibility
            ))
        }
        for index in 0..<layout.hit_regions.len {
            let record = layout.hit_regions.records.advanced(by: index).pointee
            actionRecords.append(KumiNativeCopiedActionRecord(
                actionId: record.action_id,
                actionKind: record.action_kind,
                actionOffset: record.action_offset,
                actionLength: record.action_len,
                sectionId: record.section_id,
                sourceStart: record.source_start,
                sourceEnd: record.source_end,
                semantic: .hit(record.kind),
                storage: .hitRegions
            ))
        }

        let hitActionBuffer = try copiedBytes(
            from: layout.hit_regions.action_ptr,
            length: layout.hit_regions.action_len
        )
        let accessibilityActionBuffer = try copiedBytes(
            from: layout.accessibility.action_ptr,
            length: layout.accessibility.action_len
        )
        return DecodedLayoutCache(
            textRuns: textRuns,
            ruby: ruby,
            inlineAtoms: inlineAtoms,
            accessibilityLabels: accessibilityLabels,
            actions: try validateCopiedActionRecords(
                actionRecords,
                hitActionBuffer: hitActionBuffer,
                accessibilityActionBuffer: accessibilityActionBuffer
            ),
            payloadDrawCounts: payloadDrawCounts
        )
    }

    private static func validateLayoutStructure(_ layout: KumiNativeLayout) throws -> [Int] {
        guard validateNativePointerLength(
                  UnsafeRawPointer(layout.chunks.records),
                  length: layout.chunks.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.chunk_payloads.records),
                  length: layout.chunk_payloads.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.text_runs.runs),
                  length: layout.text_runs.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.images.images),
                  length: layout.images.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.ruby.records),
                  length: layout.ruby.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.visuals.records),
                  length: layout.visuals.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.inline_atoms.records),
                  length: layout.inline_atoms.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.accessibility.records),
                  length: layout.accessibility.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.hit_regions.records),
                  length: layout.hit_regions.len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.text_runs.text_ptr),
                  length: layout.text_runs.text_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.text_runs.font_family_ptr),
                  length: layout.text_runs.font_family_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.ruby.text_ptr),
                  length: layout.ruby.text_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.ruby.font_family_ptr),
                  length: layout.ruby.font_family_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.inline_atoms.text_ptr),
                  length: layout.inline_atoms.text_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.inline_atoms.font_family_ptr),
                  length: layout.inline_atoms.font_family_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.accessibility.label_ptr),
                  length: layout.accessibility.label_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.accessibility.action_ptr),
                  length: layout.accessibility.action_len
              ),
              validateNativePointerLength(
                  UnsafeRawPointer(layout.hit_regions.action_ptr),
                  length: layout.hit_regions.action_len
              ),
              layout.chunk_payloads.len == layout.chunks.len else {
            throw KumiNativeRendererError.invalidLayoutStructure
        }

        var drawCounts: [Int] = []
        drawCounts.reserveCapacity(layout.chunk_payloads.len)
        for index in 0..<layout.chunk_payloads.len {
            let payload = layout.chunk_payloads.records.advanced(by: index).pointee
            let chunk = layout.chunks.records.advanced(by: index).pointee
            var spans = KumiNativeChunkPayloadSpans.allFamilies(
                KumiNativeRecordSpan(offset: 0, length: 0, total: 0)
            )
            spans[.textRuns] = KumiNativeRecordSpan(
                offset: payload.text_run_offset,
                length: payload.text_run_len,
                total: layout.text_runs.len
            )
            spans[.images] = KumiNativeRecordSpan(
                offset: payload.image_offset,
                length: payload.image_len,
                total: layout.images.len
            )
            spans[.ruby] = KumiNativeRecordSpan(
                offset: payload.ruby_offset,
                length: payload.ruby_len,
                total: layout.ruby.len
            )
            spans[.visuals] = KumiNativeRecordSpan(
                offset: payload.visual_offset,
                length: payload.visual_len,
                total: layout.visuals.len
            )
            spans[.inlineAtoms] = KumiNativeRecordSpan(
                offset: payload.inline_atom_offset,
                length: payload.inline_atom_len,
                total: layout.inline_atoms.len
            )
            spans[.accessibility] = KumiNativeRecordSpan(
                offset: payload.accessibility_offset,
                length: payload.accessibility_len,
                total: layout.accessibility.len
            )
            spans[.hitRegions] = KumiNativeRecordSpan(
                offset: payload.hit_region_offset,
                length: payload.hit_region_len,
                total: layout.hit_regions.len
            )
            try validateNativeChunkPayloadSpans(spans)
            guard payload.section_id == chunk.section_id,
                  payload.chunk_id == chunk.chunk_id else {
                throw KumiNativeRendererError.invalidLayoutStructure
            }

            var drawCount = 0
            for count in [
                payload.text_run_len,
                payload.image_len,
                payload.ruby_len,
                payload.inline_atom_len,
            ] {
                guard count <= Int.max - drawCount else {
                    throw KumiNativeRendererError.invalidLayoutStructure
                }
                drawCount += count
            }
            drawCounts.append(drawCount)
        }
        return drawCounts
    }

    private static func payload(
        for visible: KumiVisibleChunkRecord,
        layout: KumiNativeLayout
    ) throws -> (KumiChunkPayloadRecord, Int) {
        let index = visible.chunk_index
        guard index >= 0,
              index < layout.chunks.len,
              index < layout.chunk_payloads.len else {
            throw KumiNativeRendererError.invalidVisibleRecord
        }
        let chunk = layout.chunks.records.advanced(by: index).pointee
        let payload = layout.chunk_payloads.records.advanced(by: index).pointee
        guard visible.section_id == chunk.section_id,
              visible.chunk_id == chunk.chunk_id,
              visible.section_id == payload.section_id,
              visible.chunk_id == payload.chunk_id else {
            throw KumiNativeRendererError.invalidVisibleRecord
        }
        return (payload, index)
    }

}

public enum KumiNativeRendererError: Error {
    case abiVersionMismatch(expected: UInt32, actual: UInt32)
    case layoutFailed(UInt32)
    case visibleQueryFailed(UInt32)
    case invalidUtf8Span
    case invalidUtf8
    case invalidActionDescriptor
    case inconsistentActionDescriptor
    case invalidLayoutStructure
    case invalidVisibleRecord
}

#if canImport(CoreText)
private let nativeShapeRun: KumiShapeRunFn = coreTextShapeRun

// 漢字やかなを含まない書体の代わりは、端末の言語設定で選ばれる。日本語がない端末でも
// 日本語の字形になるよう、計測と描画の両方で本文の言語を指定する。
private let languageKey = NSAttributedString.Key(kCTLanguageAttributeName as String)
private let language = "ja"

private let coreTextShapeRun: KumiShapeRunFn = { request, glyphsPtr, glyphsCapacity, counter in
    counter?.assumingMemoryBound(to: Int.self).pointee += 1
    guard let text = try? strictString(
        from: request.text_ptr,
        bufferLength: request.text_len,
        offset: 0,
        length: request.text_len
    ), let family = try? strictString(
        from: request.font_family_ptr,
        bufferLength: request.font_family_len,
        offset: 0,
        length: request.font_family_len
    ) else {
        return 0
    }
    let attributed = NSAttributedString(
        string: text,
        attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): ctFont(
                for: request,
                family: family
            ),
            languageKey: language,
        ]
    )
    let line = CTLineCreateWithAttributedString(attributed)
    let runs = CTLineGetGlyphRuns(line) as NSArray
    let glyphCount = runs.reduce(0) { partial, item in
        partial + CTRunGetGlyphCount(item as! CTRun)
    }
    guard glyphCount <= glyphsCapacity else {
        return glyphCount
    }
    guard let glyphsPtr else {
        return 0
    }

    let clusterMap = utf16ClusterMap(for: text)
#if canImport(UIKit)
    let vertical = KumiNativeVerticalText.isVertical(writingMode: request.writing_mode)
    let upright = vertical ? KumiNativeVerticalText.uprightStarts(text) : []
#endif
    var outputOffset = 0
    for item in runs {
        let run = item as! CTRun
        let count = CTRunGetGlyphCount(run)
        var glyphs = Array(repeating: CGGlyph(), count: count)
        var advances = Array(repeating: CGSize.zero, count: count)
        var stringIndices = Array(repeating: CFIndex(0), count: count)
        CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
        CTRunGetAdvances(run, CFRange(location: 0, length: 0), &advances)
        CTRunGetStringIndices(run, CFRange(location: 0, length: 0), &stringIndices)

        for index in 0..<count {
            let advance = advances[index]
            let clusterIndex = clampedClusterIndex(
                utf16Index: stringIndices[index],
                clusterMap: clusterMap
            )
            var length = Float(max(abs(advance.width), abs(advance.height)))
#if canImport(UIKit)
            // 横組み用フォントで半角に詰まる句読点も縦組みでは漢字と同じ一枠を使う。
            if length > 0, upright.contains(stringIndices[index]) {
                length = request.font_size
            }
#endif
            glyphsPtr.advanced(by: outputOffset).pointee = KumiGlyphMetrics(
                id: UInt32(glyphs[index]),
                advance: length,
                x_offset: 0,
                y_offset: 0,
                cluster: clusterIndex,
                trim_start: 0,
                trim_end: 0
            )
            outputOffset += 1
        }
        if request.proportional {
#if canImport(UIKit)
            let rotated = stringIndices.map { vertical && !upright.contains($0) }
#else
            let rotated = [Bool](repeating: false, count: count)
#endif
            applyProportionalTrims(run, glyphs: glyphs, rotated: rotated, request: request,
                                   output: glyphsPtr.advanced(by: outputOffset - count))
        }
    }
    return glyphCount
}

// 代わりの書体が選ばれた字もあるので、要求された書体ではなく、実際に使われた書体の表を読む。
private func applyProportionalTrims(
    _ run: CTRun,
    glyphs: [CGGlyph],
    rotated: [Bool],
    request: KumiShapeRunRequest,
    output: UnsafeMutablePointer<KumiGlyphMetrics>
) {
    let attributes = CTRunGetAttributes(run) as NSDictionary
    guard !glyphs.isEmpty, let value = attributes[kCTFontAttributeName as String] else { return }
    let font = value as! CTFont
    let gpos = CTFontCopyTable(font, CTFontTableTag(kCTFontTableGPOS), []) as Data? ?? Data()
    let gsub = CTFontCopyTable(font, CTFontTableTag(kCTFontTableGSUB), []) as Data? ?? Data()
    let ids = glyphs.map(UInt32.init)
    let vertical = request.writing_mode == UInt32(KUMI_WRITING_MODE_VERTICAL_RL)
    gpos.withUnsafeBytes { gpos in
        gsub.withUnsafeBytes { gsub in
            let tables = KumiFontTables(
                gpos_ptr: gpos.bindMemory(to: UInt8.self).baseAddress, gpos_len: gpos.count,
                gsub_ptr: gsub.bindMemory(to: UInt8.self).baseAddress, gsub_len: gsub.count,
                units_per_em: UInt16(clamping: CTFontGetUnitsPerEm(font))
            )
            // 縦書きでも、横倒しで描く字は横組みの字形の空きを使う。
            for turned in Set(rotated) {
                var trims = [KumiProportionalTrim](repeating: KumiProportionalTrim(), count: ids.count)
                guard kumi_proportional_trims(tables, vertical && !turned, ids, ids.count, &trims)
                    == KUMI_FFI_OK else { return }
                for index in ids.indices where rotated[index] == turned {
                    output[index].trim_start = trims[index].start * request.font_size
                    output[index].trim_end = trims[index].end * request.font_size
                }
            }
        }
    }
}

#if canImport(UIKit)
private func uiFont(family: String, size: CGFloat, weight: UInt16) -> UIFont {
    for name in family.split(separator: ",") {
        if name == "system" || name == "sans-serif" { break }
        if let font = UIFont(name: String(name), size: size) { return font }
    }
    return UIFont.systemFont(ofSize: size, weight: uiFontWeight(weight))
}

private func uiFontWeight(_ weight: UInt16) -> UIFont.Weight {
    switch weight {
    case 700...:
        return .bold
    case 600..<700:
        return .semibold
    case 500..<600:
        return .medium
    case 300..<400:
        return .light
    default:
        return .regular
    }
}

#endif

private func ctFont(for request: KumiShapeRunRequest, family: String) -> CTFont {
#if canImport(UIKit)
    // 計測と描画で異なる代替フォントを選ぶと、文字が進むほどルビの位置がずれる。
    return uiFont(family: family, size: CGFloat(request.font_size), weight: request.font_weight) as CTFont
#else
    let traits: [CFString: Any] = [
        kCTFontWeightTrait: normalizedFontWeight(request.font_weight),
    ]
    var attributes: [CFString: Any] = [
        kCTFontTraitsAttribute: traits,
    ]
    if !family.isEmpty, family != "system" {
        attributes[kCTFontFamilyNameAttribute] = family
    }
    let descriptor = CTFontDescriptorCreateWithAttributes(attributes as CFDictionary)
    return CTFontCreateWithFontDescriptor(descriptor, CGFloat(request.font_size), nil)
#endif
}

private func normalizedFontWeight(_ weight: UInt16) -> CGFloat {
    let clamped = min(max(CGFloat(weight), 100), 900)
    return ((clamped - 400) / 500).clamped(to: -1...1)
}

private func utf16ClusterMap(for text: String) -> [UInt32] {
    var map = Array(repeating: UInt32(0), count: text.utf16.count + 1)
    var utf16Offset = 0
    for (scalarIndex, scalar) in text.unicodeScalars.enumerated() {
        for _ in scalar.utf16 {
            map[utf16Offset] = UInt32(scalarIndex)
            utf16Offset += 1
        }
    }
    map[utf16Offset] = UInt32(text.unicodeScalars.count)
    return map
}

private func clampedClusterIndex(utf16Index: CFIndex, clusterMap: [UInt32]) -> UInt32 {
    let index = max(0, min(Int(utf16Index), clusterMap.count - 1))
    return clusterMap[index]
}
#else
private let nativeShapeRun: KumiShapeRunFn = fallbackShapeRun
#endif

private let fallbackShapeRun: KumiShapeRunFn = { request, glyphsPtr, glyphsCapacity, counter in
    counter?.assumingMemoryBound(to: Int.self).pointee += 1
    guard let text = try? strictString(
        from: request.text_ptr,
        bufferLength: request.text_len,
        offset: 0,
        length: request.text_len
    ) else {
        return 0
    }
    let glyphCount = text.unicodeScalars.count
    guard glyphCount <= glyphsCapacity else {
        return glyphCount
    }
    guard let glyphsPtr else {
        return 0
    }

    for (cluster, scalar) in text.unicodeScalars.enumerated() {
        let isAscii = scalar.value < 0x80
        let advance = request.font_size * (isAscii ? 0.55 : 1.0)
        glyphsPtr.advanced(by: cluster).pointee = KumiGlyphMetrics(
            id: scalar.value,
            advance: advance,
            x_offset: 0,
            y_offset: 0,
            cluster: UInt32(cluster),
            trim_start: 0,
            trim_end: 0
        )
    }
    return glyphCount
}

private func copiedBytes(from base: UnsafePointer<UInt8>?, length: Int) throws -> [UInt8] {
    guard length >= 0, length == 0 || base != nil else {
        throw KumiNativeRendererError.invalidUtf8Span
    }
    guard length > 0 else {
        return []
    }
    return Array(UnsafeBufferPointer(start: base!, count: length))
}

private extension Comparable {
    func clamped(to range: ClosedRange<Self>) -> Self {
        min(max(self, range.lowerBound), range.upperBound)
    }
}

#if canImport(UIKit)
public protocol KumiNativeImageProvider: AnyObject {
    func image(forAssetId assetId: UInt32) -> UIImage?
}

private final class KumiActionAccessibilityElement: UIAccessibilityElement {
    weak var owner: KumiNativeTextView?
    let generation: UInt64
    let action: KumiNativeAction

    init(owner: KumiNativeTextView, generation: UInt64, action: KumiNativeAction) {
        self.owner = owner
        self.generation = generation
        self.action = action
        super.init(accessibilityContainer: owner)
    }

    override func accessibilityActivate() -> Bool {
        owner?.activateAccessibilityElement(
            self,
            generation: generation,
            action: action
        ) ?? false
    }
}

public final class KumiNativeTextView: UIView, KumiNativeDrawSink {
#if SWIFT_PACKAGE
    // 比較専用。アプリからは既存の文書を変更せず描画面だけを切り替える。
    var librarySurface: LibraryMetalSource?
    var demoOverflow: CGFloat { leftOverflow }
    @_spi(KumiDeveloper) public var onDemoDraw: ((Double) -> Void)?
    @_spi(KumiDeveloper) public var onDemoMetalFailure: (() -> Void)?

    func demoEvents() throws -> [KumiNativeDrawEvent] {
        let sink = KumiNativeRecordingDrawSink()
        _ = try renderer.drawVisible(viewportX: -renderer.leftOverflow, viewportY: 0,
            viewportWidth: Float(bounds.width) + renderer.leftOverflow,
            viewportHeight: max(Float(bounds.height), renderer.contentHeight), into: sink)
        return sink.events
    }
#endif
    public var onAction: ((KumiNativeAction) -> Bool)?
    /// ホストが受け取らなかった操作の渡し先。SDK が標準の画面を有効にしたときだけ設定する。
    var onUnhandledAction: ((KumiNativeAction) -> Bool)?
    private var actionHandler: ((KumiNativeAction) -> Bool)? {
        guard let fallback = onUnhandledAction else { return onAction }
        let host = onAction
        return { [weak self] action in
            if host?(action) == true { return true }
            // ホストが本文を差し替えてから断った場合は、前の本文の位置を使わない。
            guard self?.sourceGeneration.value == action.sourceGeneration else { return false }
            return fallback(action)
        }
    }
    public var viewportOrigin: CGPoint = .zero {
        didSet {
            guard viewportOrigin != oldValue else {
                return
            }
            invalidateAccessibilityElements()
#if SWIFT_PACKAGE
            if let surface = librarySurface { surface.scroll() }
            else { setNeedsDisplay() }
#else
            setNeedsDisplay()
#endif
            scheduleAccessibilityGeometryNotification(allowScrollViewOwner: false)
        }
    }
    public var visibleViewportSize: CGSize? {
        didSet {
            if visibleViewportSize != oldValue {
                invalidateAccessibilityElements()
                setNeedsLayout()
                setNeedsDisplay()
            }
        }
    }
    public var visibleViewportRect: CGRect {
        CGRect(origin: viewportOrigin, size: visibleViewportSize ?? bounds.size)
    }
    public var appliesViewportTranslation = true {
        didSet {
            if appliesViewportTranslation != oldValue {
                invalidateAccessibilityElements()
                setNeedsDisplay()
                scheduleAccessibilityGeometryNotification(allowScrollViewOwner: true)
            }
        }
    }
    public weak var imageProvider: KumiNativeImageProvider? {
        didSet {
            setNeedsDisplay()
        }
    }

    private let renderer = KumiNativeRendererSample()
    private var currentText = ""
    private var currentFormat = KumiNativeSourceFormat.plainText
    private var sourceGeneration: KumiCheckedGeneration
    private var layoutGeneration: KumiCheckedGeneration
    private var accessibilityGeneration: KumiCheckedGeneration
    private var actionDispatchIsDisabled = false
    private var lastProcessedLayoutInput: LayoutInputKey?
    private var verticalTextLayoutCache: [VerticalTextLayoutKey: KumiNativeVerticalRunLayout] = [:]
    private var cachedNativeAccessibilityItems: [KumiNativeAccessibilityItem] = []
    private var cachedAccessibilityElements: [UIAccessibilityElement] = []
    private var cachedAccessibilityElementIndices: [ObjectIdentifier: Int] = [:]
    private var accessibilityElementsAreDirty = false
    private var accessibilityGeometryNotificationIsPending = false
    // 横書きのラベルは、高さの確定後も同じ幅であれば改行と描画の結果を共有できる。
    var sizesByWidth = false

    func laidOutHeight(_ text: String, format: KumiNativeSourceFormat, width: CGFloat) -> CGFloat? {
        guard sizesByWidth, renderer.hasLayout, let input = lastProcessedLayoutInput,
              input.viewportSize.width == width, input.format == format, input.text == text else { return nil }
        return ceil(contentHeight)
    }

    internal private(set) var nativeLayoutAttemptCount = 0
    internal private(set) var accessibilityExtractionAttemptCount = 0
    internal var sourceGenerationValue: UInt64 { sourceGeneration.value }
    internal var layoutGenerationValue: UInt64 { layoutGeneration.value }
    internal var sourceGenerationIsExhausted: Bool { sourceGeneration.isExhausted }
    internal var layoutGenerationIsExhausted: Bool { layoutGeneration.isExhausted }
    internal var accessibilityGenerationValue: UInt64 { accessibilityGeneration.value }
    internal var accessibilityGenerationIsExhausted: Bool {
        accessibilityGeneration.isExhausted
    }
    internal var hasNativeLayout: Bool { renderer.hasLayout }
#if KUMI_NATIVE_PROFILE
    private var profileImageDrawCount: UInt64 = 0
    private var profileVerticalLayoutBuildCount: UInt64 = 0
    private var profileAccessibilityExtractionGeneration: UInt64 = 0
    private let profileAccessibilityExtractionOutcomes = KumiNativeProfileExtractionOutcomeStore()

    public var profileCoreRelayoutAttemptCount: UInt64 {
        UInt64(nativeLayoutAttemptCount)
    }

    public var profileHostShaperInvocationCount: UInt64 {
        renderer.profileHostShaperInvocationCount
    }

    public var profileVisibleBufferResizeCount: UInt64 {
        renderer.profileVisibleBufferResizeCount
    }

    public var profileVerticalLayoutBuildCountSnapshot: UInt64 {
        profileVerticalLayoutBuildCount
    }

    public var profileImageDrawCountSnapshot: UInt64 {
        profileImageDrawCount
    }

    public var profileAccessibilityExtractionAttemptCountSnapshot: UInt64 {
        UInt64(accessibilityExtractionAttemptCount)
    }

    public func profilePrepareAccessibilityExtraction() -> UInt64 {
        profileAccessibilityExtractionOutcomes.clear()
        return profileAccessibilityExtractionGeneration
    }

    public func profileConsumeAccessibilityExtraction(
        newerThan priorGeneration: UInt64
    ) -> KumiNativeProfileExtractionEvent? {
        profileAccessibilityExtractionOutcomes.consume(
            expectedGeneration: profileAccessibilityExtractionGeneration,
            newerThan: priorGeneration
        )
    }
#endif
    internal lazy var accessibilityItemsExtractor: () throws -> [KumiNativeAccessibilityItem] = {
        [unowned self] in
        let viewport = visibleViewportRect
        return try renderer.visibleAccessibilityItems(
            viewportX: Float(viewport.origin.x),
            viewportY: Float(viewport.origin.y),
            viewportWidth: Float(viewport.width),
            viewportHeight: Float(viewport.height),
            sourceGeneration: sourceGeneration.value
        )
    }
    internal lazy var actionQuery: (CGPoint, CGRect) throws -> KumiNativeResolvedAction? = {
        [unowned self] point, viewport in
        try renderer.action(
            at: point,
            viewport: viewport,
            sourceGeneration: sourceGeneration.value,
            layoutGeneration: layoutGeneration.value
        )
    }
#if targetEnvironment(simulator)
    internal var accessibilityNotificationObserver: ((UIAccessibility.Notification, Any?) -> Void)?
#endif

    public var nativeAccessibilityItems: [KumiNativeAccessibilityItem] {
        ensureAccessibilityElementsCurrent()
        return cachedNativeAccessibilityItems
    }

    public override init(frame: CGRect) {
        sourceGeneration = KumiCheckedGeneration()
        layoutGeneration = KumiCheckedGeneration()
        accessibilityGeneration = KumiCheckedGeneration()
        super.init(frame: frame)
        configure()
    }

    internal init(
        frame: CGRect,
        sourceGeneration: KumiCheckedGeneration,
        layoutGeneration: KumiCheckedGeneration,
        accessibilityGeneration: KumiCheckedGeneration = KumiCheckedGeneration()
    ) {
        self.sourceGeneration = sourceGeneration
        self.layoutGeneration = layoutGeneration
        self.accessibilityGeneration = accessibilityGeneration
        super.init(frame: frame)
        configure()
    }

    public required init?(coder: NSCoder) {
        sourceGeneration = KumiCheckedGeneration()
        layoutGeneration = KumiCheckedGeneration()
        accessibilityGeneration = KumiCheckedGeneration()
        super.init(coder: coder)
        configure()
    }

    public func setPlainText(_ text: String) throws {
        try setSource(text, format: .plainText)
    }

    public func setXhtml(_ text: String) throws {
        try setSource(text, format: .xhtml)
    }

    public func setSource(_ text: String, format: KumiNativeSourceFormat) throws {
        let sourceChanged = text != currentText || format != currentFormat
        guard sourceChanged else {
            try relayout()
            return
        }
        currentText = text
        currentFormat = format
        verticalTextLayoutCache.removeAll(keepingCapacity: true)
        guard sourceGeneration.advance() != nil else {
            disableActionsAndClearLayout()
            finishLayoutTransition(currentLayoutInput, advanceLayoutGeneration: false)
            return
        }
        try relayout()
    }

    public func relayout() throws {
        guard !sourceGeneration.isExhausted,
              !layoutGeneration.isExhausted else {
            disableActionsAndClearLayout()
            return
        }
        let input = currentLayoutInput
        guard input != lastProcessedLayoutInput else {
            return
        }

        invalidateAccessibilityElements()
        if sizesByWidth, input.viewportSize.height > 0,
           laidOutHeight(input.text, format: input.format, width: input.viewportSize.width) != nil {
            lastProcessedLayoutInput = input
            setNeedsDisplay()
            return
        }
        guard input.viewportSize.width > 0, input.viewportSize.height > 0 else {
            renderer.freeLayout()
            publishEmptyAccessibilityCache()
            finishLayoutTransition(input)
            return
        }
        guard !currentText.isEmpty else {
            renderer.freeLayout()
            publishEmptyAccessibilityCache()
            finishLayoutTransition(input)
            return
        }

        nativeLayoutAttemptCount += 1
        do {
            try renderer.layoutSource(
                currentText,
                format: currentFormat,
                viewportWidth: Float(input.viewportSize.width),
                viewportHeight: Float(input.viewportSize.height)
            )
        } catch {
            renderer.freeLayout()
            currentText = ""
            verticalTextLayoutCache.removeAll(keepingCapacity: true)
            publishEmptyAccessibilityCache()
            finishLayoutTransition(currentLayoutInput)
            throw error
        }
        finishLayoutTransition(input)
    }

    /// 注の番号は一文字ほどしかなく、指で正確に触れにくい。標準の画面を使うときだけ周囲も調べる。
    private func action(near point: CGPoint, in viewport: CGRect) -> KumiNativeResolvedAction? {
        if let exact = try? actionQuery(point, viewport) { return exact }
        guard onUnhandledAction != nil else { return nil }
        for distance in [8, 16] as [CGFloat] {
            for (x, y) in [(0, -1), (0, 1), (-1, 0), (1, 0)] as [(CGFloat, CGFloat)] {
                let nearby = CGPoint(x: point.x + x * distance, y: point.y + y * distance)
                if let found = try? actionQuery(nearby, viewport) { return found }
            }
        }
        return nil
    }

    @discardableResult
    internal func dispatchAction(
        at localPoint: CGPoint,
        coordinateMode: KumiNativeContentCoordinateMode
    ) -> Bool {
        guard !actionDispatchIsDisabled, let callback = actionHandler else {
            return false
        }
        let expectedSourceGeneration = sourceGeneration.value
        let expectedLayoutGeneration = layoutGeneration.value
        let viewport = visibleViewportRect
        let documentPoint = kumiNativeDocumentPoint(
            from: localPoint,
            viewportOrigin: viewport.origin,
            mode: coordinateMode
        )
        guard let resolved = action(near: documentPoint, in: viewport),
              resolved.action.sourceGeneration == expectedSourceGeneration,
              resolved.layoutGeneration == expectedLayoutGeneration,
              sourceGeneration.value == expectedSourceGeneration,
              layoutGeneration.value == expectedLayoutGeneration,
              !sourceGeneration.isExhausted,
              !layoutGeneration.isExhausted else {
            return false
        }
        let copiedAction = resolved.action
        let copiedCallback = callback
        return copiedCallback(copiedAction)
    }

    fileprivate func activateAccessibilityElement(
        _ element: KumiActionAccessibilityElement,
        generation: UInt64,
        action: KumiNativeAction
    ) -> Bool {
        guard !accessibilityGeneration.isExhausted,
              generation == accessibilityGeneration.value,
              let elementIndex = cachedAccessibilityElementIndices[ObjectIdentifier(element)],
              cachedAccessibilityElements.indices.contains(elementIndex),
              cachedAccessibilityElements[elementIndex] === element,
              !actionDispatchIsDisabled,
              !sourceGeneration.isExhausted,
              !layoutGeneration.isExhausted,
              action.sourceGeneration == sourceGeneration.value,
              let callback = actionHandler else {
            return false
        }
        let copiedAction = action
        let copiedCallback = callback
        return copiedCallback(copiedAction)
    }

#if targetEnvironment(simulator)
    internal func makeDetachedAccessibilityActionElementForTesting(
        copying element: UIAccessibilityElement
    ) -> UIAccessibilityElement? {
        guard let source = element as? KumiActionAccessibilityElement,
              source.owner === self,
              source.generation == accessibilityGeneration.value,
              cachedAccessibilityElementIndices[ObjectIdentifier(source)] != nil else {
            return nil
        }
        let detached = KumiActionAccessibilityElement(
            owner: self,
            generation: source.generation,
            action: source.action
        )
        detached.accessibilityLabel = source.accessibilityLabel
        detached.accessibilityTraits = source.accessibilityTraits
        detached.accessibilityFrameInContainerSpace = source.accessibilityFrameInContainerSpace
        return detached
    }
#endif

    public override var intrinsicContentSize: CGSize {
        CGSize(width: bounds.width, height: CGFloat(renderer.contentHeight))
    }

    fileprivate var leftOverflow: CGFloat { CGFloat(renderer.leftOverflow) }

    func readingAnchor(at offset: UInt32? = nil, in viewport: CGRect? = nil) -> (start: UInt32, rect: CGRect)? {
        renderer.readingAnchor(in: viewport ?? visibleViewportRect, at: offset)
    }

    // 選択開始時だけ、描画と同じ位置・正規化済み本文を読む。ルビの読みは別レコードにある。
    func visitSelectionRuns(_ visit: (UInt32, UInt32, String, CGRect, Bool) -> Void) {
        renderer.visitSelectionRuns(visit)
    }

    public var contentHeight: CGFloat {
        CGFloat(renderer.contentHeight)
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        try? relayout()
    }

    fileprivate var cullsOffscreenRuns = false

    public override func draw(_ rect: CGRect) {
#if KUMI_NATIVE_PROFILE
        let profileDrawStartNs = KumiNativeProfileClock.nowNanoseconds()
        var profileDrawError: Error?
        defer {
            KumiNativeProfileProbe.recordDraw(
                startNs: profileDrawStartNs,
                endNs: KumiNativeProfileClock.nowNanoseconds(),
                error: profileDrawError
            )
        }
#endif
        guard let context = UIGraphicsGetCurrentContext() else {
            return
        }
#if SWIFT_PACKAGE
        if let surface = librarySurface {
            context.clear(rect)
            surface.refresh()
            return
        }
        let demoStart = onDemoDraw == nil ? nil : CACurrentMediaTime()
        defer { if let demoStart { onDemoDraw?(CACurrentMediaTime() - demoStart) } }
#endif
        let viewport = visibleViewportRect
        context.saveGState()
        context.clip(to: rect)
        if appliesViewportTranslation {
            context.translateBy(x: -viewportOrigin.x, y: -viewportOrigin.y)
        }
#if KUMI_NATIVE_PROFILE
        do {
            _ = try renderer.drawVisible(
                viewportX: Float(viewport.origin.x),
                viewportY: Float(viewport.origin.y),
                viewportWidth: Float(viewport.width),
                viewportHeight: Float(viewport.height),
                into: self
            )
        } catch {
            profileDrawError = error
        }
#else
        _ = try? renderer.drawVisible(
            viewportX: Float(viewport.origin.x),
            viewportY: Float(viewport.origin.y),
            viewportWidth: Float(viewport.width),
            viewportHeight: Float(viewport.height),
            into: self
        )
#endif
        context.restoreGState()
    }

    public func drawTextRun(_ run: KumiDrawTextRun) {
        let destination = CGRect(
            x: CGFloat(run.x),
            y: CGFloat(run.y),
            width: CGFloat(run.width),
            height: CGFloat(run.height)
        )
        // 長文の一区間が同じチャンクでも、画面外の行まで一文字ずつ描かない。
        if cullsOffscreenRuns && !visibleViewportRect.intersects(destination) { return }
        let attributes = textAttributes(
            fontFamily: run.fontFamily,
            fontSize: CGFloat(run.fontSize),
            fontWeight: run.fontWeight,
            colorRgba: run.colorRgba
        )
        if KumiNativeVerticalText.isVertical(writingMode: run.writingMode),
           let context = UIGraphicsGetCurrentContext() {
            drawVerticalText(
                run.text,
                fontFamily: run.fontFamily,
                fontSize: run.fontSize,
                fontWeight: run.fontWeight,
                in: destination,
                attributes: attributes,
                context: context
            )
        } else {
            Self.drawHorizontalText(run.text, in: destination, attributes: attributes)
        }
    }

    public func drawRuby(_ ruby: KumiDrawRuby) {
        let vertical = KumiNativeVerticalText.isVertical(writingMode: ruby.writingMode)
        let destination = CGRect(
            x: CGFloat(ruby.rubyX),
            y: CGFloat(ruby.rubyY),
            width: CGFloat(ruby.rubyWidth),
            height: CGFloat(ruby.rubyHeight)
        )
        // 親文字より長い読みも一行に収め、描画時の再改行で末尾が消えるのを防ぐ。
        let length = vertical ? destination.height : destination.width
        let thickness = vertical ? destination.width : destination.height
        let size = min(thickness, length / CGFloat(max(1, ruby.text.count)))
        guard size > 0 else { return }
        let attributes = textAttributes(
            fontFamily: ruby.fontFamily,
            fontSize: size,
            fontWeight: ruby.fontWeight,
            colorRgba: ruby.colorRgba
        )
        if vertical, let context = UIGraphicsGetCurrentContext() {
            drawVerticalText(
                ruby.text,
                fontFamily: ruby.fontFamily,
                fontSize: Float(size),
                fontWeight: ruby.fontWeight,
                in: destination,
                attributes: attributes,
                context: context
            )
        } else {
            Self.drawHorizontalText(ruby.text, in: destination, attributes: attributes, centered: true)
        }
    }

    nonisolated static func drawHorizontalText(
        _ text: String, in rect: CGRect, attributes: [NSAttributedString.Key: Any], centered: Bool = false
    ) {
        let string = text as NSString
        let measured = string.size(withAttributes: attributes)
        let x = centered ? rect.midX - measured.width * 0.5 : rect.minX
        // 改行位置は組版済み。UIKit で再び折り返すと行末の句読点が欠ける。
        string.draw(at: CGPoint(x: x, y: rect.midY - measured.height * 0.5), withAttributes: attributes)
    }

    public func drawInlineAtom(_ atom: KumiDrawInlineAtom) {
        let attributes = textAttributes(
            fontFamily: atom.fontFamily,
            fontSize: CGFloat(atom.fontSize),
            fontWeight: atom.fontWeight,
            colorRgba: atom.colorRgba
        )
        let destination = CGRect(
            x: CGFloat(atom.x),
            y: CGFloat(atom.y),
            width: CGFloat(atom.width),
            height: CGFloat(atom.height)
        )
        if KumiNativeVerticalText.isVertical(writingMode: atom.writingMode),
           atom.kind != UInt32(KUMI_INLINE_ATOM_TATE_CHU_YOKO),
           let context = UIGraphicsGetCurrentContext() {
            drawVerticalText(
                atom.text,
                fontFamily: atom.fontFamily,
                fontSize: atom.fontSize,
                fontWeight: atom.fontWeight,
                in: destination,
                attributes: attributes,
                context: context
            )
        } else {
            Self.drawHorizontalText(
                atom.text, in: destination, attributes: attributes,
                centered: KumiNativeVerticalText.isVertical(writingMode: atom.writingMode)
            )
        }
    }

    public func drawImage(_ image: KumiDrawImage) {
#if KUMI_NATIVE_PROFILE
        profileImageDrawCount += 1
#endif
        let destination = CGRect(
            x: CGFloat(image.x),
            y: CGFloat(image.y),
            width: CGFloat(image.width),
            height: CGFloat(image.height)
        )
        if let resolved = imageProvider?.image(forAssetId: image.assetId) {
            resolved.draw(in: destination)
        } else {
            UIColor(red: 0.88, green: 0.89, blue: 0.91, alpha: 1).setFill()
            UIRectFill(destination)
        }
    }

    private func drawVerticalText(
        _ text: String,
        fontFamily: String,
        fontSize: Float,
        fontWeight: UInt16,
        in rect: CGRect,
        attributes: [NSAttributedString.Key: Any],
        context: CGContext
    ) {
        let key = VerticalTextLayoutKey(
            text: text,
            fontFamily: fontFamily,
            fontSize: fontSize,
            fontWeight: fontWeight,
            width: Float(rect.width),
            height: Float(rect.height)
        )
        let layout: KumiNativeVerticalRunLayout
        if let cached = verticalTextLayoutCache[key] {
            layout = cached
        } else {
            if verticalTextLayoutCache.count >= 512 {
                verticalTextLayoutCache.removeAll(keepingCapacity: true)
            }
            layout = KumiNativeVerticalText.layout(text, height: rect.height, attributes: attributes)
            verticalTextLayoutCache[key] = layout
#if KUMI_NATIVE_PROFILE
            profileVerticalLayoutBuildCount += 1
#endif
        }
        KumiNativeVerticalText.draw(layout, in: rect, attributes: attributes, context: context)
    }

    private struct VerticalTextLayoutKey: Hashable {
        let text: String
        let fontFamily: String
        let fontSize: Float
        let fontWeight: UInt16
        let width: Float
        let height: Float
    }

    private struct LayoutInputKey: Equatable {
        let text: String
        let format: KumiNativeSourceFormat
        let viewportSize: CGSize
    }

    private var currentLayoutInput: LayoutInputKey {
        LayoutInputKey(
            text: currentText,
            format: currentFormat,
            viewportSize: visibleViewportRect.size
        )
    }

    private func finishLayoutTransition(
        _ input: LayoutInputKey,
        advanceLayoutGeneration: Bool = true
    ) {
        lastProcessedLayoutInput = input
        if advanceLayoutGeneration, layoutGeneration.advance() == nil {
            disableActionsAndClearLayout()
        }
        accessibilityGeometryNotificationIsPending = false
        postAccessibilityNotification(.layoutChanged, nil)
        invalidateIntrinsicContentSize()
        setNeedsDisplay()
    }

    private func disableActionsAndClearLayout() {
        actionDispatchIsDisabled = true
        renderer.freeLayout()
        verticalTextLayoutCache.removeAll(keepingCapacity: true)
        invalidateAccessibilityElements()
        publishEmptyAccessibilityCache()
    }

    func textAttributes(
        fontFamily: String,
        fontSize: CGFloat,
        fontWeight: UInt16,
        colorRgba: UInt32
    ) -> [NSAttributedString.Key: Any] {
        [
            .font: uiFont(family: fontFamily, size: fontSize, weight: fontWeight),
            .foregroundColor: uiColor(rgba: colorRgba),
            languageKey: language,
        ]
    }

    private func uiColor(rgba: UInt32) -> UIColor {
        UIColor(
            red: CGFloat((rgba >> 24) & 0xff) / 255.0,
            green: CGFloat((rgba >> 16) & 0xff) / 255.0,
            blue: CGFloat((rgba >> 8) & 0xff) / 255.0,
            alpha: CGFloat(rgba & 0xff) / 255.0
        )
    }

    private func configure() {
        isOpaque = true
        backgroundColor = .white
        isAccessibilityElement = false
        let recognizer = UITapGestureRecognizer(target: self, action: #selector(handleTap(_:)))
        recognizer.cancelsTouchesInView = false
        addGestureRecognizer(recognizer)
    }

    @objc internal func handleTap(_ recognizer: UITapGestureRecognizer) {
        guard recognizer.state == .ended else {
            return
        }
        let mode: KumiNativeContentCoordinateMode = appliesViewportTranslation
            ? .viewportTranslated
            : .documentChild
        _ = dispatchAction(at: recognizer.location(in: self), coordinateMode: mode)
    }

    public override func accessibilityElementCount() -> Int {
        ensureAccessibilityElementsCurrent()
        return cachedAccessibilityElements.count
    }

    public override func accessibilityElement(at index: Int) -> Any? {
        ensureAccessibilityElementsCurrent()
        guard cachedAccessibilityElements.indices.contains(index) else {
            return nil
        }
        return cachedAccessibilityElements[index]
    }

    public override func index(ofAccessibilityElement element: Any) -> Int {
        ensureAccessibilityElementsCurrent()
        guard let target = element as? UIAccessibilityElement,
              let index = cachedAccessibilityElementIndices[ObjectIdentifier(target)],
              cachedAccessibilityElements.indices.contains(index),
              cachedAccessibilityElements[index] === target else {
            return NSNotFound
        }
        return index
    }

    /// 指定した原文位置の要素へ読み上げの焦点を移す。
    ///
    /// 要素はスクロールや組み直しのたびに作り直すため、呼ばれた時点の配列から探す。
    @discardableResult
    func focusAccessibility(at offset: UInt32) -> Bool {
        ensureAccessibilityElementsCurrent()
        let items = cachedNativeAccessibilityItems
        // 段落の原文範囲は中の参照を含む。操作できる要素との一致を先に調べる。
        guard let index = items.firstIndex(where: { $0.action != nil && $0.sourceStart == offset })
            ?? items.indices.filter({ items[$0].sourceEnd > offset }).min(by: {
                items[$0].sourceStart < items[$1].sourceStart
            }), cachedAccessibilityElements.indices.contains(index) else { return false }
        postAccessibilityNotification(.layoutChanged, cachedAccessibilityElements[index])
        return true
    }

    private func invalidateAccessibilityElements() {
        guard accessibilityGeneration.advance() != nil else {
            disableAccessibilityElements()
            return
        }
        cachedNativeAccessibilityItems = []
        cachedAccessibilityElements = []
        cachedAccessibilityElementIndices = [:]
        accessibilityElementsAreDirty = true
    }

    private func ensureAccessibilityElementsCurrent() {
        guard !accessibilityGeneration.isExhausted,
              accessibilityElementsAreDirty else {
            return
        }
        let viewport = visibleViewportRect
        guard viewport.width > 0, viewport.height > 0 else {
            publishEmptyAccessibilityCache()
            return
        }

        publishEmptyAccessibilityCache()
        let extractionGeneration = accessibilityGeneration.value
        accessibilityExtractionAttemptCount += 1
#if KUMI_NATIVE_PROFILE
        profileAccessibilityExtractionGeneration += 1
        let profileGeneration = profileAccessibilityExtractionGeneration
#endif
        do {
            let items = try accessibilityItemsExtractor()
            guard !accessibilityGeneration.isExhausted,
                  accessibilityGeneration.value == extractionGeneration,
                  !accessibilityElementsAreDirty else {
                return
            }
            let translation = appliesViewportTranslation ? viewportOrigin : .zero
            let elements = items.map { item in
                let element: UIAccessibilityElement
                switch item.role {
                case UInt32(KUMI_ACCESSIBILITY_ROLE_LINK),
                     UInt32(KUMI_ACCESSIBILITY_ROLE_NOTE):
                    if let action = item.action {
                        element = KumiActionAccessibilityElement(
                            owner: self,
                            generation: extractionGeneration,
                            action: action
                        )
                    } else {
                        element = UIAccessibilityElement(accessibilityContainer: self)
                    }
                default:
                    element = UIAccessibilityElement(accessibilityContainer: self)
                }
                element.accessibilityLabel = item.label
                element.accessibilityTraits = accessibilityTraits(for: item.role)
                element.accessibilityFrameInContainerSpace = CGRect(
                    x: CGFloat(item.x) - translation.x,
                    y: CGFloat(item.y) - translation.y,
                    width: CGFloat(item.width),
                    height: CGFloat(item.height)
                )
                return element
            }
            var elementIndices: [ObjectIdentifier: Int] = [:]
            elementIndices.reserveCapacity(elements.count)
            for (index, element) in elements.enumerated() {
                elementIndices[ObjectIdentifier(element)] = index
            }
            cachedNativeAccessibilityItems = items
            cachedAccessibilityElements = elements
            cachedAccessibilityElementIndices = elementIndices
#if KUMI_NATIVE_PROFILE
            _ = profileAccessibilityExtractionOutcomes.record(
                generation: profileGeneration,
                outcome: .success
            )
#endif
        } catch {
#if KUMI_NATIVE_PROFILE
            _ = profileAccessibilityExtractionOutcomes.record(
                generation: profileGeneration,
                outcome: .failure(String(describing: error))
            )
#endif
            return
        }
    }

    private func publishEmptyAccessibilityCache() {
        cachedNativeAccessibilityItems = []
        cachedAccessibilityElements = []
        cachedAccessibilityElementIndices = [:]
        accessibilityElementsAreDirty = false
    }

    private func disableAccessibilityElements() {
        cachedNativeAccessibilityItems = []
        cachedAccessibilityElements = []
        cachedAccessibilityElementIndices = [:]
        accessibilityElementsAreDirty = false
    }

    private func scheduleAccessibilityGeometryNotification(allowScrollViewOwner: Bool) {
        guard shouldPostAccessibilityGeometryNotification,
              (allowScrollViewOwner || !isDocumentChildOfScrollView),
              !accessibilityGeometryNotificationIsPending else {
            return
        }
        accessibilityGeometryNotificationIsPending = true
        RunLoop.main.perform(inModes: [.default]) { [weak self] in
            guard let self,
                  self.accessibilityGeometryNotificationIsPending else {
                return
            }
            self.accessibilityGeometryNotificationIsPending = false
            guard self.shouldPostAccessibilityGeometryNotification else {
                return
            }
            self.postAccessibilityNotification(.layoutChanged, nil)
        }
    }

    private var shouldPostAccessibilityGeometryNotification: Bool {
        guard let window else {
            return false
        }
        return !window.isHidden
            && window.alpha > 0
            && !isHidden
            && alpha > 0
            && bounds.width > 0
            && bounds.height > 0
    }

    private var isDocumentChildOfScrollView: Bool {
        guard !appliesViewportTranslation else {
            return false
        }
        var ancestor = superview
        while let current = ancestor {
            if current is UIScrollView {
                return true
            }
            ancestor = current.superview
        }
        return false
    }

    private func postAccessibilityNotification(
        _ notification: UIAccessibility.Notification,
        _ argument: Any?
    ) {
#if targetEnvironment(simulator)
        if let observer = accessibilityNotificationObserver {
            observer(notification, argument)
            return
        }
#endif
        UIAccessibility.post(notification: notification, argument: argument)
    }

    private func accessibilityTraits(for role: UInt32) -> UIAccessibilityTraits {
        switch role {
        case UInt32(KUMI_ACCESSIBILITY_ROLE_LINK):
            return .link
        case UInt32(KUMI_ACCESSIBILITY_ROLE_IMAGE):
            return .image
        case UInt32(KUMI_ACCESSIBILITY_ROLE_NOTE):
            return .button
        default:
            return .staticText
        }
    }
}

public final class KumiNativeScrollView: UIScrollView, UIScrollViewDelegate {
    public let textView = KumiNativeTextView()
    private var pinnedOverflow: CGFloat?

    // 大きな文字で長文を再生するときも、描画用のビットマップを画面サイズに抑える。
    func useViewportSizedCanvas() {
        pinnedOverflow = 0
        textView.appliesViewportTranslation = true
        textView.cullsOffscreenRuns = true
    }

    public override init(frame: CGRect) {
        super.init(frame: frame)
        configure()
    }

    public required init?(coder: NSCoder) {
        super.init(coder: coder)
        configure()
    }

    public func setPlainText(_ text: String) throws {
        updateVisibleViewport()
        try textView.setPlainText(text)
        updateContentGeometry()
    }

    public func setXhtml(_ text: String) throws {
        updateVisibleViewport()
        try textView.setXhtml(text)
        updateContentGeometry()
    }

    public func setSource(_ text: String, format: KumiNativeSourceFormat) throws {
        updateVisibleViewport()
        try textView.setSource(text, format: format)
        updateContentGeometry()
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        updateVisibleViewport()
        updateContentGeometry()
        try? textView.relayout()
        updateContentGeometry()
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        updateVisibleViewport()
    }

    private func configure() {
        delegate = self
        textView.appliesViewportTranslation = false
        textView.visibleViewportSize = bounds.size
        addSubview(textView)
    }

    private func updateContentGeometry() {
        let height = max(bounds.height, textView.contentHeight)
        let overflow = textView.leftOverflow
        let size = CGSize(width: bounds.width + overflow, height: height)
        if let previous = pinnedOverflow {
            pinnedOverflow = overflow
            if contentSize != size { contentSize = size }
            if previous != overflow { contentOffset.x = overflow }
            updateVisibleViewport()
            return
        }
        let resetOrigin = textView.bounds.minX != -overflow
        textView.frame = CGRect(origin: .zero, size: size)
        textView.bounds.origin.x = -overflow
        contentSize = size
        if resetOrigin {
            contentOffset.x = overflow
            updateVisibleViewport()
        }
    }

    private func updateVisibleViewport() {
        textView.visibleViewportSize = bounds.size
        if let overflow = pinnedOverflow {
            if textView.frame != bounds { textView.frame = bounds }
            textView.viewportOrigin = CGPoint(x: contentOffset.x - overflow, y: contentOffset.y)
            return
        }
        textView.viewportOrigin = CGPoint(x: contentOffset.x + textView.bounds.minX, y: contentOffset.y)
    }
}
#endif

#if canImport(UIKit)
extension KumiNativeRendererSample {
    // 初めて選択したときだけ Rust の選択矩形を取得し、同じ章の繰り返しで再利用する。
    static func readerSelection(_ xhtml: String, size: CGSize) -> [CGRect] {
        let bytes = Array(xhtml.utf8)
        let layout = bytes.withUnsafeBufferPointer { buffer in
            kumi_layout_selection_fragments_with_shaper(
                UInt32(KUMI_SOURCE_FORMAT_XHTML), buffer.baseAddress, buffer.count,
                Float(size.width), Float(size.height), 0, UInt32.max,
                KumiHostShaper(shape_run: nativeShapeRun, user_data: nil))
        }
        defer { kumi_selection_layout_free(layout) }
        guard layout.error_code == UInt32(KUMI_FFI_OK), let fragments = layout.fragments else { return [] }
        return UnsafeBufferPointer(start: fragments, count: layout.len).map {
            CGRect(x: CGFloat($0.x), y: CGFloat($0.y), width: CGFloat($0.width), height: CGFloat($0.height))
        }
    }
}
#endif
