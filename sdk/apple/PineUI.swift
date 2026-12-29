import SwiftUI
import UIKit

/// 固定幅（縦書きは固定高）のラベル。行数 0 は制限なし。
public struct PineLabelView: UIViewRepresentable {
    public var text: String
    public var style: PineTextStyle
    public var lines: Int

    public init(_ text: String, style: PineTextStyle = .init(), lines: Int = 0) {
        self.text = text
        self.style = style
        self.lines = lines
    }
    public func makeUIView(context: Context) -> PineLabel { PineLabel() }
    public func updateUIView(_ view: PineLabel, context: Context) {
        view.style = style
        view.numberOfLines = lines
        if view.text != text { view.text = text }
    }
    @available(iOS 16, *)
    public func sizeThatFits(_ proposal: ProposedViewSize, uiView: PineLabel, context: Context) -> CGSize? {
        guard (uiView.vertical ? proposal.height : proposal.width) != nil else { return nil }
        return uiView.sizeThatFits(proposal.replacingUnspecifiedDimensions())
    }
}

public struct PineReaderView: UIViewRepresentable {
    public var text: String
    public var style: PineTextStyle
    public init(_ text: String, style: PineTextStyle = .init()) {
        self.text = text
        self.style = style
    }
    public func makeUIView(context: Context) -> PineTextView { PineTextView() }
    public func updateUIView(_ view: PineTextView, context: Context) {
        view.style = style
        if view.text != text { view.text = text }
    }
}
