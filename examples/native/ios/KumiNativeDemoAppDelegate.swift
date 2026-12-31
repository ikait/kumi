#if canImport(UIKit)
import UIKit

@main
public final class KumiNativeDemoAppDelegate: UIResponder, UIApplicationDelegate {
    public func application(
        _ application: UIApplication,
        configurationForConnecting session: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        // 外部ディスプレイに繋いだときは、画面を分けずに本体の表示をそのまま映す。
        if session.role == .windowApplication {
            // 手作業で組み立てるアプリはモジュール名が変わり、Info.plist に書いたクラス名では
            // 見つからないことがあるため、型で指定する。
            configuration.delegateClass = KumiNativeDemoSceneDelegate.self
        }
        return configuration
    }
}

final class KumiNativeDemoSceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    // シーンは切断後に同じプロセスで繋ぎ直されることがある。画像比較や性能計測をやり直して
    // 結果を上書きしないよう、起動引数の処理と画面の生成はプロセスで一度だけ行う。
    private static let root = makeRoot()

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = Self.root
        window.makeKeyAndVisible()
        self.window = window
    }

    private static func makeRoot() -> UIViewController {
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("--kumi-capture-goldens") {
            let updateGoldens = arguments.contains("--kumi-update-goldens")
            DispatchQueue.main.async {
                KumiNativeGoldenCapture.run(updateGoldens: updateGoldens)
            }
            return UIViewController()
        }
#if KUMI_NATIVE_PROFILE
        if KumiNativeProfileLaunchConfiguration.isRequested(arguments: arguments) {
            KumiNativeProfileBootstrap.deleteFixedResult()
            do {
                let launch = try KumiNativeProfileLaunchConfiguration.parse(arguments: arguments)
                let demo = KumiNativeDemoViewController()
                demo.configureProfileLaunch(launch)
                return demo
            } catch {
                KumiNativeProfileBootstrap.reportLaunchFailure(arguments: arguments, error: error)
                return UIViewController()
            }
        }
#endif
        return KumiNativeDemoViewController()
    }
}
#endif
