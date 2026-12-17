import LocalAuthentication
import UIKit

// Face ID lock. When the setting is on, the app is covered until the person unlocks it with
// Face ID (or the device passcode): at launch, and again every time the app returns from the
// background. The cover also hides the app in the app switcher.

@_cdecl("npgo_applock_boot")
public func npgo_applock_boot() {
    DispatchQueue.main.async { AppLock.shared.boot() }
}

@_cdecl("npgo_ios_set_face_id_lock")
public func npgo_ios_set_face_id_lock(_ enabled: Bool) {
    DispatchQueue.main.async { AppLock.shared.setEnabled(enabled) }
}

private func appLockEmit(_ key: String, _ value: String) {
    key.withCString { keyPointer in
        value.withCString { valuePointer in
            npgo_ios_on_native_settings_event(keyPointer, valuePointer)
        }
    }
}

final class AppLock: NSObject {
    static let shared = AppLock()

    private static let defaultsKey = "npgo.faceIDLock"

    private var enabled: Bool
    /// True from launch (or from the app going to the background) until the person unlocks.
    private var locked: Bool
    private var cover: LockCoverView?
    private var evaluating = false
    private var booted = false

    override init() {
        let saved = UserDefaults.standard.bool(forKey: AppLock.defaultsKey)
        enabled = saved
        locked = saved
        super.init()
    }

    func boot() {
        guard !booted else { return }
        booted = true
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(willResignActive), name: UIApplication.willResignActiveNotification, object: nil)
        center.addObserver(self, selector: #selector(didEnterBackground), name: UIApplication.didEnterBackgroundNotification, object: nil)
        center.addObserver(self, selector: #selector(didBecomeActive), name: UIApplication.didBecomeActiveNotification, object: nil)
        if enabled {
            showCover()
        }
    }

    /// The setting changed in Settings (or Rust is telling the saved value at start-up).
    func setEnabled(_ on: Bool) {
        guard on != enabled else { return }
        if on {
            // Check that it works before turning it on, and let the system ask for permission
            // now, while the person is looking at the switch.
            let context = LAContext()
            var error: NSError?
            guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
                // No Face ID and no passcode: nothing could unlock the app again.
                appLockEmit("face_id", "0")
                return
            }
            context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "Turn on the biometric lock") { ok, _ in
                DispatchQueue.main.async {
                    if ok {
                        self.enabled = true
                        self.locked = false
                        UserDefaults.standard.set(true, forKey: AppLock.defaultsKey)
                    } else {
                        appLockEmit("face_id", "0")
                    }
                }
            }
        } else {
            enabled = false
            locked = false
            UserDefaults.standard.set(false, forKey: AppLock.defaultsKey)
            hideCover()
        }
    }

    @objc private func willResignActive() {
        // Hide the app in the app switcher (and under the Face ID prompt's backdrop).
        if enabled {
            showCover()
        }
    }

    @objc private func didEnterBackground() {
        if enabled {
            locked = true
            showCover()
        }
    }

    @objc private func didBecomeActive() {
        guard enabled else {
            hideCover()
            return
        }
        if locked {
            showCover()
            authenticate()
        } else {
            // Only the notification shade or Control Center went over the app.
            hideCover()
        }
    }

    private func showCover() {
        guard let window = activeKeyWindow() else { return }
        let view = cover ?? LockCoverView()
        cover = view
        view.onUnlock = { [weak self] in self?.authenticate() }
        if view.superview !== window {
            view.frame = window.bounds
            view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            window.addSubview(view)
        } else {
            window.bringSubviewToFront(view)
        }
    }

    private func hideCover() {
        guard let view = cover else { return }
        cover = nil
        UIView.animate(withDuration: 0.2, animations: { view.alpha = 0 }, completion: { _ in
            view.removeFromSuperview()
        })
    }

    private func authenticate() {
        guard enabled, locked, !evaluating else { return }
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            // The device lost its passcode: do not lock the person out of their own app.
            locked = false
            hideCover()
            return
        }
        evaluating = true
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "Unlock NP Stop!") { [weak self] ok, _ in
            DispatchQueue.main.async {
                guard let self else { return }
                self.evaluating = false
                if ok {
                    self.locked = false
                    self.hideCover()
                }
            }
        }
    }
}

/// Opaque screen shown while the app is locked.
private final class LockCoverView: UIView {
    var onUnlock: (() -> Void)?

    private let icon = UIImageView()
    private let title = UILabel()
    private let button = UIButton(type: .system)

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .systemBackground

        icon.image = UIImage(
            systemName: "lock.fill",
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 44, weight: .semibold)
        )
        icon.tintColor = .label
        icon.contentMode = .scaleAspectFit

        title.text = "NP Stop! is locked"
        title.font = UIFont.systemFont(ofSize: 20, weight: .semibold)
        title.textColor = .label
        title.textAlignment = .center

        var configuration = UIButton.Configuration.filled()
        configuration.title = "Unlock"
        configuration.image = UIImage(systemName: "faceid")
        configuration.imagePadding = 8
        configuration.cornerStyle = .capsule
        button.configuration = configuration
        button.addAction(UIAction { [weak self] _ in self?.onUnlock?() }, for: .touchUpInside)

        let stack = UIStackView(arrangedSubviews: [icon, title, button])
        stack.axis = .vertical
        stack.alignment = .center
        stack.spacing = 18
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.centerXAnchor.constraint(equalTo: centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }
}
