import UIKit

/// マーカーに付けるメモを編集する。保存できるまで画面を閉じず、入力した文章を失わないようにする。
final class NoteEditor: UIViewController, UITextViewDelegate {
    private let item: Annotation
    private let isNew: Bool
    private let save: (Annotation) throws -> Void
    private let delete: (NoteEditor) -> Void
    private let field = UITextView()
    private lazy var saveButton: UIBarButtonItem = {
        let button = UIBarButtonItem(title: "保存", style: .done, target: self, action: #selector(commit))
        // iOS 26 からは塗りの上に白い文字で描かれる。暗い外観の明るい強調色では読めないので、明るい外観の色で塗る。
        if #available(iOS 26, *) { button.tintColor = accent.resolvedColor(with: UITraitCollection(userInterfaceStyle: .light)) }
        return button
    }()

    init(_ item: Annotation, isNew: Bool, save: @escaping (Annotation) throws -> Void,
         delete: @escaping (NoteEditor) -> Void) {
        self.item = item
        self.isNew = isNew
        self.save = save
        self.delete = delete
        super.init(nibName: nil, bundle: nil)
        title = "メモ"
    }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        navigationItem.leftBarButtonItem = UIBarButtonItem(barButtonSystemItem: .cancel, target: self, action: #selector(cancel))
        navigationItem.rightBarButtonItem = saveButton
        let quote = label("", 15)
        let text = item.anchor.quote.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        quote.attributedText = NSAttributedString(string: String(text.prefix(200)), attributes: [
            .backgroundColor: MarkView.marker, .foregroundColor: ink, .font: UIFont.preferredFont(forTextStyle: .subheadline),
        ])
        quote.numberOfLines = 3
        quote.lineBreakMode = .byTruncatingTail
        field.text = item.note
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        field.textContainerInset = UIEdgeInsets(top: 12, left: 10, bottom: 12, right: 10)
        field.backgroundColor = .secondarySystemBackground
        field.layer.cornerRadius = 12
        field.accessibilityLabel = "メモの本文"
        field.accessibilityIdentifier = "noteText"
        field.delegate = self
        let remove = UIButton(type: .system)
        remove.setTitle("マーカーとメモを削除", for: .normal)
        remove.setTitleColor(.systemRed, for: .normal)
        remove.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            delete(self)
        }, for: .touchUpInside)
        remove.isHidden = isNew
        let stack = UIStackView(arrangedSubviews: [quote, field, remove])
        stack.axis = .vertical
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 12),
            stack.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor, constant: -12),
        ])
        quote.setContentCompressionResistancePriority(.required, for: .vertical)
        field.setContentHuggingPriority(.defaultLow, for: .vertical)
    }

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        field.becomeFirstResponder()
    }

    // 書きかけのメモを、下へのスワイプで捨てないようにする。
    func textViewDidChange(_ textView: UITextView) { isModalInPresentation = field.text != item.note }

    @objc private func cancel() {
        guard field.text != item.note else { dismiss(animated: true); return }
        let alert = UIAlertController(title: "変更を破棄しますか？", message: nil, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "編集を続ける", style: .cancel))
        alert.addAction(UIAlertAction(title: "破棄", style: .destructive) { [weak self] _ in self?.dismiss(animated: true) })
        present(alert, animated: true)
    }

    @objc private func commit() {
        var next = item
        next.note = field.text.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            try save(next)
            dismiss(animated: true)
        } catch { showSaveFailure() }
    }
}

extension UIViewController {
    func showSaveFailure() {
        let alert = UIAlertController(title: "保存できませんでした", message: "端末の空き容量を確認してください。以前のしおりとメモは残っています。",
                                      preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "閉じる", style: .default))
        present(alert, animated: true)
    }
}
