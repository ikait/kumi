import UIKit

/// リンクと傍点を UTF-16 範囲から XHTML に変換する。元の属性も読み戻せる。
public struct KumiAttributedText {
    public static let emphasis = NSAttributedString.Key("dev.kumi.emphasis")
    public let attributedString: NSAttributedString

    public init(_ value: NSAttributedString) {
        attributedString = NSAttributedString(attributedString: value)
    }

    public var xhtml: String {
        func escape(_ s: String) -> String {
            s.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
                .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
        }
        var body = "<body><p>"
        let source = attributedString.string as NSString
        attributedString.enumerateAttributes(in: NSRange(location: 0, length: source.length)) { attrs, range, _ in
            let link = (attrs[.link] as? URL)?.absoluteString ?? attrs[.link] as? String
            body += source.substring(with: range).components(separatedBy: "\n").map { part in
                guard !part.isEmpty else { return "" }
                var value = escape(part)
                if attrs[Self.emphasis] as? Bool == true { value = "<em>\(value)</em>" }
                if let link { value = "<a href=\"\(escape(link))\">\(value)</a>" }
                return value
            }.joined(separator: "</p><p>")
        }
        return body + "</p></body>"
    }
}

public extension KumiLabel {
    func setAttributedText(_ value: NSAttributedString) throws { try setXhtml(KumiAttributedText(value).xhtml) }
}
public extension KumiTextView {
    func setAttributedText(_ value: NSAttributedString) throws { try setXhtml(KumiAttributedText(value).xhtml) }
}
