#if canImport(UIKit)
import UIKit

/// 両 OS で共有する組版見本。gallery.json に一行加え、同じ名前の XHTML を置くと一覧に増える。
struct GallerySample: Decodable {
    let id: String
    let title: String
    /// 画面に出ているかを自動テストで確かめる文字列。画像は代替テキストで指定する。
    let expect: [String]

    static func load() throws -> [GallerySample] {
        try JSONDecoder().decode([GallerySample].self, from: Data(contentsOf: file("gallery.json")))
    }

    func source() throws -> String {
        try String(contentsOf: Self.file(id + ".xhtml"), encoding: .utf8)
    }

    static func file(_ name: String) throws -> URL {
        guard let url = Bundle.main.url(forResource: name, withExtension: nil, subdirectory: "gallery") else {
            throw CocoaError(.fileNoSuchFile, userInfo: [NSFilePathErrorKey: "gallery/" + name])
        }
        return url
    }
}

/// 描画側から渡されるのは文書内の出現順の番号だけなので、img の src を同じ順に並べておく。
private final class GalleryImages: PineNativeImageProvider {
    private let images: [UIImage?]

    init(source: String) {
        let pattern = try! NSRegularExpression(pattern: #"<img\b[^>]*?\bsrc="([^"]+)""#)
        let text = source as NSString
        images = pattern.matches(in: source, range: NSRange(location: 0, length: text.length)).map {
            (try? GallerySample.file(text.substring(with: $0.range(at: 1)))).flatMap { UIImage(contentsOfFile: $0.path) }
        }
    }

    func image(forAssetId assetId: UInt32) -> UIImage? {
        images.indices.contains(Int(assetId)) ? images[Int(assetId)] : nil
    }
}

final class TypographyGallery: UITableViewController {
    private var samples: [GallerySample] = []

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "組版見本"
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "sample")
        do {
            samples = try GallerySample.load()
        } catch {
            let label = UILabel()
            label.text = "見本を読み込めません\n\(error.localizedDescription)"
            label.numberOfLines = 0
            label.textAlignment = .center
            tableView.backgroundView = label
        }
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { samples.count }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "sample", for: indexPath)
        cell.textLabel?.text = samples[indexPath.row].title
        cell.accessoryType = .disclosureIndicator
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        navigationController?.pushViewController(GalleryPage(samples[indexPath.row]), animated: true)
    }
}

/// 読書画面は同じ行送りの行へ描画命令を集め直すため、段組や表の座標を保てない。
/// ここでは組版結果の座標のまま描く SDK の表示部品を使う。
final class GalleryPage: UIViewController {
    // 見本を選び直しても、比べている組み方向を保つ。
    private static var vertical = false

    let sample: GallerySample
    let body = PineTextView()
    private(set) var failure: Error?
    private let directions = UISegmentedControl(items: ["横書き", "縦書き"])
    private let message = UILabel()
    private var images: GalleryImages?
    private var shownSize = CGSize.zero

    var vertical: Bool {
        get { Self.vertical }
        set {
            Self.vertical = newValue
            directions.selectedSegmentIndex = newValue ? 1 : 0
            show()
        }
    }

    init(_ sample: GallerySample) {
        self.sample = sample
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = sample.title
        view.backgroundColor = .systemBackground
        // 見本の文字色は白い紙面を前提にしている。画面全体を明るくすると、端末の配色に従う上部の題名が読めなくなる。
        let paper = UIView()
        paper.backgroundColor = .white
        for item in [body, message] as [UIView] { item.overrideUserInterfaceStyle = .light }
        directions.selectedSegmentIndex = vertical ? 1 : 0
        directions.accessibilityLabel = "組み方向"
        directions.accessibilityIdentifier = "galleryDirection"
        directions.addTarget(self, action: #selector(changeDirection), for: .valueChanged)
        message.numberOfLines = 0
        message.textAlignment = .center
        message.isHidden = true
        let safe = view.safeAreaLayoutGuide
        for item in [paper, directions, body, message] as [UIView] {
            item.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(item)
        }
        NSLayoutConstraint.activate([
            directions.topAnchor.constraint(equalTo: safe.topAnchor, constant: 12),
            directions.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            directions.widthAnchor.constraint(equalToConstant: 200),
            body.topAnchor.constraint(equalTo: directions.bottomAnchor, constant: 20),
            body.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 24),
            body.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -24),
            body.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -20),
            paper.topAnchor.constraint(equalTo: body.topAnchor, constant: -12),
            paper.leadingAnchor.constraint(equalTo: body.leadingAnchor, constant: -12),
            paper.trailingAnchor.constraint(equalTo: body.trailingAnchor, constant: 12),
            paper.bottomAnchor.constraint(equalTo: body.bottomAnchor, constant: 12),
            message.centerYAnchor.constraint(equalTo: body.centerYAnchor),
            message.leadingAnchor.constraint(equalTo: body.leadingAnchor),
            message.trailingAnchor.constraint(equalTo: body.trailingAnchor),
        ])
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if body.bounds.size != shownSize { show() }
    }

    @objc private func changeDirection() { vertical = directions.selectedSegmentIndex == 1 }

    private func show() {
        guard isViewLoaded, !body.bounds.isEmpty else { return }
        shownSize = body.bounds.size
        body.layoutIfNeeded()
        // 脚注を紙面の末尾に置く処理と改ページの指定は、紙面の寸法があるときだけ働く。
        var style = PineTextStyle()
        style.writingMode = vertical ? .verticalRL : .horizontal
        style.pageExtent = Double(vertical ? shownSize.width : shownSize.height)
        do {
            let source = try sample.source()
            let provider = GalleryImages(source: source)
            images = provider
            body.renderer.imageProvider = provider
            body.style = style
            try body.setXhtml(source)
            failure = nil
        } catch {
            failure = error
            message.text = "この大きさでは表示できません\n\(error)"
        }
        message.isHidden = failure == nil
        body.isHidden = failure != nil
    }
}

/// 全見本を両方の組み方向で開き、結果と各紙面の画像を Documents/gallery に残す。
enum GalleryCheck {
    private struct Failure: LocalizedError {
        let errorDescription: String?
        init(_ text: String) { errorDescription = text }
    }

    static func run(in navigation: UINavigationController) {
        let folder = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("gallery")
        var result = "passed"
        // 切り替え途中の画面を撮らない。
        UIView.setAnimationsEnabled(false)
        defer { UIView.setAnimationsEnabled(true) }
        do {
            try? FileManager.default.removeItem(at: folder)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let samples = try GallerySample.load()
            guard !samples.isEmpty else { throw Failure("見本がありません") }
            for sample in samples {
                let page = GalleryPage(sample)
                navigation.setViewControllers([navigation.viewControllers[0], page], animated: false)
                navigation.view.layoutIfNeeded()
                for vertical in [false, true] {
                    page.vertical = vertical
                    try check(page, name: "\(sample.id)-\(vertical ? "vertical" : "horizontal")", folder: folder)
                }
            }
        } catch {
            result = "failed: \(error.localizedDescription)"
        }
        try? result.write(to: folder.appendingPathComponent("status"), atomically: true, encoding: .utf8)
    }

    private static func check(_ page: GalleryPage, name: String, folder: URL) throws {
        if let failure = page.failure { throw Failure("\(name): \(failure)") }
        let body = page.body
        let scroll = body.scrollView
        let vertical = page.vertical
        let size = body.bounds.size
        let end = scroll.contentSize.width - size.width
        let length = vertical ? scroll.contentSize.width / size.width : scroll.contentSize.height / size.height
        var labels = ""
        for index in 0..<max(1, Int((length - 0.01).rounded(.up))) {
            // 縦書きの先頭は右端にある。
            scroll.contentOffset = vertical
                ? CGPoint(x: end - CGFloat(index) * size.width, y: 0)
                : CGPoint(x: 0, y: CGFloat(index) * size.height)
            page.view.layoutIfNeeded()
            for item in body.renderer.nativeAccessibilityItems {
                labels += item.label + "\n"
                let (start, stop) = vertical ? (item.y, item.y + item.height) : (item.x, item.x + item.width)
                let limit = Float(vertical ? size.height : size.width)
                guard start >= -0.5, stop <= limit + 0.5 else {
                    throw Failure("\(name): 紙面からはみ出しています \(item.label)")
                }
            }
            let screen: UIView = page.view.window ?? page.view
            let shot = UIGraphicsImageRenderer(bounds: screen.bounds).image { _ in
                screen.drawHierarchy(in: screen.bounds, afterScreenUpdates: true)
            }
            try shot.pngData()?.write(to: folder.appendingPathComponent("\(name)-\(index + 1).png"))
            let paper = UIGraphicsImageRenderer(bounds: body.bounds).image { _ in
                body.drawHierarchy(in: body.bounds, afterScreenUpdates: true)
            }
            guard hasInk(paper) else { throw Failure("\(name): \(index + 1) 枚目に何も描かれていません") }
        }
        for text in page.sample.expect where !labels.contains(text) {
            throw Failure("\(name): 「\(text)」が表示されていません")
        }
    }

    private static func hasInk(_ image: UIImage) -> Bool {
        guard let source = image.cgImage else { return false }
        var pixels = [UInt8](repeating: 255, count: source.width * source.height)
        return pixels.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: source.width, height: source.height,
                bitsPerComponent: 8, bytesPerRow: source.width, space: CGColorSpaceCreateDeviceGray(),
                bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
            context.draw(source, in: CGRect(x: 0, y: 0, width: source.width, height: source.height))
            return buffer.contains { $0 < 160 }
        }
    }
}
#endif
