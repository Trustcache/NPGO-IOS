import UIKit

// MARK: - Edge-swipe back
//
// The app's screens are drawn by egui, so there is no UINavigationController to provide the
// iOS swipe-back. This recogniser watches the left screen edge and reports the finger's
// progress to Rust (`npgo_ios_on_swipe_back`), which slides the page with the finger and goes
// back when it is released far enough, or fast enough.

@_cdecl("npgo_ios_set_swipe_back_enabled")
public func npgo_ios_set_swipe_back_enabled(_ enabled: Bool) {
    let apply = { EdgeSwipe.shared.setEnabled(enabled) }
    if Thread.isMainThread {
        apply()
    } else {
        DispatchQueue.main.async(execute: apply)
    }
}

final class EdgeSwipe: NSObject, UIGestureRecognizerDelegate {
    static let shared = EdgeSwipe()

    private var enabled = false
    private weak var attachedTo: UIView?
    private let recognizer = UIScreenEdgePanGestureRecognizer()

    private override init() {
        super.init()
        recognizer.edges = .left
        recognizer.addTarget(self, action: #selector(handle(_:)))
        recognizer.delegate = self
        recognizer.isEnabled = false
    }

    func setEnabled(_ on: Bool) {
        enabled = on
        recognizer.isEnabled = on
        if on {
            attach(attempt: 0)
        }
    }

    /// The app view may not exist yet at launch (or a sheet may cover it): try again shortly.
    private func attach(attempt: Int) {
        guard enabled else { return }
        if let host = LiquidGlass.hostView() {
            if attachedTo !== host {
                recognizer.view?.removeGestureRecognizer(recognizer)
                host.addGestureRecognizer(recognizer)
                attachedTo = host
            }
            return
        }
        guard attempt < 40 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            self?.attach(attempt: attempt + 1)
        }
    }

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        enabled
    }

    @objc private func handle(_ gesture: UIScreenEdgePanGestureRecognizer) {
        guard let view = gesture.view else { return }
        let width = max(view.bounds.width, 1)
        let travel = gesture.translation(in: view).x
        let progress = Float(min(max(travel / width, 0), 1))
        let velocity = Float(gesture.velocity(in: view).x / width)
        switch gesture.state {
        case .began:
            npgo_ios_on_swipe_back(0, 0, 0)
        case .changed:
            npgo_ios_on_swipe_back(1, progress, velocity)
        case .ended:
            // Far enough, or flicked quickly enough, goes back; otherwise the page returns.
            let goBack = progress > 0.33 || (velocity > 0.9 && progress > 0.05)
            if goBack {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
            }
            npgo_ios_on_swipe_back(goBack ? 2 : 3, progress, velocity)
        case .cancelled, .failed:
            npgo_ios_on_swipe_back(3, progress, velocity)
        default:
            break
        }
    }
}
