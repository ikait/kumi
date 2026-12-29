#if canImport(UIKit)
import UIKit

@main
public final class PineNativeDemoAppDelegate: UIResponder, UIApplicationDelegate {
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
            configuration.delegateClass = PineNativeDemoSceneDelegate.self
        }
        return configuration
    }
}

final class PineNativeDemoSceneDelegate: UIResponder, UIWindowSceneDelegate {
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
        if arguments.contains("--pine-capture-goldens") {
            let updateGoldens = arguments.contains("--pine-update-goldens")
            DispatchQueue.main.async {
                PineNativeGoldenCapture.run(updateGoldens: updateGoldens)
            }
            return UIViewController()
        }
#if PINE_NATIVE_PROFILE
        if PineNativeProfileLaunchConfiguration.isRequested(arguments: arguments) {
            PineNativeProfileBootstrap.deleteFixedResult()
            do {
                let launch = try PineNativeProfileLaunchConfiguration.parse(arguments: arguments)
                let demo = PineNativeDemoViewController()
                demo.configureProfileLaunch(launch)
                return demo
            } catch {
                PineNativeProfileBootstrap.reportLaunchFailure(arguments: arguments, error: error)
                return UIViewController()
            }
        }
#endif
        return PineNativeDemoViewController()
    }
}
#endif
