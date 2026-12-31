import SwiftUI
import UIKit

/// 固定幅（縦書きは固定高）のラベル。行数 0 は制限なし。
public struct KumiLabelView: UIViewRepresentable {
    public var text: String
    public var style: KumiTextStyle
    public var lines: Int

    public init(_ text: String, style: KumiTextStyle = .init(), lines: Int = 0) {
        self.text = text
        self.style = style
        self.lines = lines
    }
    public func makeUIView(context: Context) -> KumiLabel { KumiLabel() }
    public func updateUIView(_ view: KumiLabel, context: Context) {
        view.style = style
        view.numberOfLines = lines
        if view.text != text { view.text = text }
    }
    @available(iOS 16, *)
    public func sizeThatFits(_ proposal: ProposedViewSize, uiView: KumiLabel, context: Context) -> CGSize? {
        guard (uiView.vertical ? proposal.height : proposal.width) != nil else { return nil }
        return uiView.sizeThatFits(proposal.replacingUnspecifiedDimensions())
    }
}

public struct KumiReaderView: UIViewRepresentable {
    public var text: String
    public var style: KumiTextStyle
    public init(_ text: String, style: KumiTextStyle = .init()) {
        self.text = text
        self.style = style
    }
    public func makeUIView(context: Context) -> KumiTextView { KumiTextView() }
    public func updateUIView(_ view: KumiTextView, context: Context) {
        view.style = style
        if view.text != text { view.text = text }
    }
}
