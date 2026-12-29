import Foundation
import ImageIO
import CoreGraphics

struct Ink {
    let width: Int
    let height: Int
    let pixels: [UInt8]

    init(_ path: String) {
        guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            fputs("Cannot read \(path)\n", stderr)
            exit(2)
        }
        width = image.width
        height = image.height
        var data = [UInt8](repeating: 255, count: width * height)
        data.withUnsafeMutableBytes { bytes in
            let context = CGContext(data: bytes.baseAddress, width: image.width, height: image.height,
                bitsPerComponent: 8, bytesPerRow: image.width, space: CGColorSpaceCreateDeviceGray(),
                bitmapInfo: CGImageAlphaInfo.none.rawValue)!
            context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        }
        pixels = data
    }

    func count(_ xs: Range<Int>, _ ys: Range<Int>) -> Int {
        var total = 0
        for y in ys {
            for x in xs where pixels[y * width + x] < 180 { total += 1 }
        }
        return total
    }
}

// 固定サイズの描画サンプルで「漢」の読みが二文字ともあり、本文との間に空白があるか調べる。
func checkSample(_ image: Ink, vertical: Bool) -> String? {
    guard image.width == 390, image.height == 844 else { return "描画サイズが違います" }
    if vertical {
        let baseEnd = (366..<382).last { image.count($0..<($0 + 1), 106..<122) > 0 }
        let rubyStart = (382..<390).first { image.count($0..<($0 + 1), 106..<122) > 0 }
        guard let baseEnd, let rubyStart, (1...3).contains(rubyStart - baseEnd - 1) else {
            return "縦書きのルビと本文の間隔が不正です"
        }
        guard image.count(382..<390, 106..<114) >= 4,
              image.count(382..<390, 115..<122) >= 4,
              image.count(366..<381, 106..<122) >= 20 else { return "漢または縦書きの読みが欠けています" }
        // 縦中横の両桁と次の「日」が別の領域に収まることを確認する。
        guard image.count(366..<374, 123..<137) >= 8,
              image.count(374..<382, 123..<137) >= 8,
              image.count(366..<382, 137..<138) == 0,
              image.count(366..<382, 138..<155) >= 20 else { return "縦中横の欠落または詰まりがあります" }
    } else {
        // 画素の丸め方が OS で異なるため、読みの下端と親文字の上端の間の空白を探す。
        let rubyEnd = (0..<8).last { image.count(30..<48, $0..<($0 + 1)) > 0 }
        let baseStart = (8..<24).first { image.count(30..<48, $0..<($0 + 1)) > 0 }
        guard let rubyEnd, let baseStart, (1...3).contains(baseStart - rubyEnd - 1) else {
            return "横書きのルビと本文の間隔が不正です"
        }
        guard image.count(30..<38, 0..<8) >= 4,
              image.count(40..<48, 0..<8) >= 4,
              image.count(30..<48, 8..<24) >= 20 else { return "漢または横書きの読みが欠けています" }
    }
    return nil
}

let paths = CommandLine.arguments.dropFirst()
guard !paths.isEmpty else {
    fputs("usage: swift check-reading-pixels.swift PNG...\n", stderr)
    exit(2)
}
var failed = false
for path in paths {
    if let error = checkSample(Ink(path), vertical: path.hasSuffix("-vertical.png")) {
        fputs("\(path)  \(error)\n", stderr)
        failed = true
    }
}
exit(failed ? 1 : 0)
