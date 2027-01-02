import UIKit
import AVFoundation
import os.log

private let scanLog = OSLog(subsystem: "com.apprewrite.npgo", category: "AppRewriteScan")

private final class ScanReticleOverlay: UIView {
    var focusPoint: CGPoint? {
        didSet { setNeedsDisplay() }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isUserInteractionEnabled = false
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func draw(_ rect: CGRect) {
        guard let ctx = UIGraphicsGetCurrentContext() else { return }
        let short = min(rect.width, rect.height)
        let boxSide = short * 0.70
        let box = CGRect(
            x: (rect.width - boxSide) / 2.0,
            y: (rect.height - boxSide) / 2.0,
            width: boxSide,
            height: boxSide
        )

        ctx.setFillColor(UIColor.black.withAlphaComponent(0.45).cgColor)
        ctx.fill(rect)
        ctx.clear(box)

        let corner: CGFloat = 26
        ctx.setStrokeColor(UIColor.white.cgColor)
        ctx.setLineWidth(3.5)
        ctx.setLineCap(.round)

        let corners: [(CGPoint, CGPoint, CGPoint)] = [
            (CGPoint(x: box.minX, y: box.minY + corner), CGPoint(x: box.minX, y: box.minY), CGPoint(x: box.minX + corner, y: box.minY)),
            (CGPoint(x: box.maxX - corner, y: box.minY), CGPoint(x: box.maxX, y: box.minY), CGPoint(x: box.maxX, y: box.minY + corner)),
            (CGPoint(x: box.maxX, y: box.maxY - corner), CGPoint(x: box.maxX, y: box.maxY), CGPoint(x: box.maxX - corner, y: box.maxY)),
            (CGPoint(x: box.minX + corner, y: box.maxY), CGPoint(x: box.minX, y: box.maxY), CGPoint(x: box.minX, y: box.maxY - corner)),
        ]
        for (a, b, c) in corners {
            ctx.move(to: a)
            ctx.addLine(to: b)
            ctx.addLine(to: c)
        }
        ctx.strokePath()

        if let pt = focusPoint {
            let ring = CGRect(x: pt.x - 32, y: pt.y - 32, width: 64, height: 64)
            ctx.setStrokeColor(UIColor.systemYellow.cgColor)
            ctx.setLineWidth(2.0)
            ctx.stroke(ring)
        }
    }
}

final class QrScanViewController: UIViewController, AVCaptureVideoDataOutputSampleBufferDelegate {
    private let enhancedDetection: Bool
    private let speedupCam: Bool

    private let session = AVCaptureSession()
    private let sessionQueue = DispatchQueue(label: "com.apprewrite.npgo.camera.session")
    private let decodeQueue = DispatchQueue(label: "com.apprewrite.npgo.camera.decode")
    private var captureDevice: AVCaptureDevice?
    private var previewLayer: AVCaptureVideoPreviewLayer!
    private var overlay: ScanReticleOverlay!

    private let statusLabel = UILabel()
    private let zoomBadge = UILabel()
    private let errorLabel = UILabel()
    private let rotateButton = ScannerGlassButton(symbol: "rotate.right")
    private let zoomButton = ScannerGlassButton(symbol: "plus.magnifyingglass")
    /// What the zoom button zooms to (set in Settings): 2×, 3× or 4×.
    private let zoomLevel: CGFloat

    private var isDecoding = false
    private let decodeLock = NSLock()
    private var decodeCount: Int = 0
    private var foundResult = false
    private var currentZoom: CGFloat = 1.0
    private var pinchStartZoom: CGFloat = 1.0
    private var lastAutoZoomAt: CFTimeInterval = 0
    /// Set once the person zooms by hand (the button or a pinch): the automatic zoom of the
    /// enhanced detector then leaves the zoom alone.
    private var manualZoom = false
    private var lastLocatedAt: CFTimeInterval = 0
    private var previewQuarterTurns: Int = 0
    private let roiFraction: CGFloat = 0.85

    init(enhancedDetection: Bool, speedupCam: Bool, zoomLevel: Int = 2) {
        self.enhancedDetection = enhancedDetection
        self.speedupCam = speedupCam
        self.zoomLevel = CGFloat(min(max(zoomLevel, 2), 4))
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black

        previewLayer = AVCaptureVideoPreviewLayer(session: session)
        previewLayer.videoGravity = .resizeAspectFill
        view.layer.addSublayer(previewLayer)

        overlay = ScanReticleOverlay(frame: view.bounds)
        overlay.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(overlay)

        setupChrome()
        setupGestures()
        checkPermissionAndStart()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer.frame = view.bounds
        applyPreviewOrientation()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        sessionQueue.async { [session] in
            if session.isRunning {
                session.stopRunning()
            }
        }
    }

    private func setupChrome() {
        let safe = view.safeAreaLayoutGuide

        zoomBadge.text = "1.0×"
        zoomBadge.textColor = .white
        zoomBadge.backgroundColor = UIColor.black.withAlphaComponent(0.55)
        zoomBadge.font = .monospacedDigitSystemFont(ofSize: 13, weight: .semibold)
        zoomBadge.textAlignment = .center
        zoomBadge.layer.cornerRadius = 8
        zoomBadge.clipsToBounds = true
        zoomBadge.translatesAutoresizingMaskIntoConstraints = false

        rotateButton.accessibilityLabel = "Rotate the camera view"
        rotateButton.addTarget(self, action: #selector(onRotateTapped), for: .touchUpInside)
        zoomButton.accessibilityLabel = "Zoom"
        zoomButton.addTarget(self, action: #selector(onZoomTapped), for: .touchUpInside)

        statusLabel.text = "Point camera at the class attendance QR code"
        statusLabel.textColor = .white
        statusLabel.font = .systemFont(ofSize: 14, weight: .medium)
        statusLabel.textAlignment = .center
        statusLabel.numberOfLines = 2
        statusLabel.translatesAutoresizingMaskIntoConstraints = false

        errorLabel.textColor = .systemRed
        errorLabel.font = .systemFont(ofSize: 13, weight: .medium)
        errorLabel.textAlignment = .center
        errorLabel.numberOfLines = 0
        errorLabel.isHidden = true
        errorLabel.translatesAutoresizingMaskIntoConstraints = false

        let cancelBtn = UIButton(type: .system)
        cancelBtn.setTitle("Cancel", for: .normal)
        cancelBtn.setTitleColor(.white, for: .normal)
        cancelBtn.backgroundColor = UIColor.white.withAlphaComponent(0.18)
        cancelBtn.titleLabel?.font = .systemFont(ofSize: 16, weight: .semibold)
        cancelBtn.layer.cornerRadius = 12
        cancelBtn.addTarget(self, action: #selector(onCancelTapped), for: .touchUpInside)
        cancelBtn.translatesAutoresizingMaskIntoConstraints = false

        let panel = UIView()
        panel.backgroundColor = UIColor.black.withAlphaComponent(0.65)
        panel.translatesAutoresizingMaskIntoConstraints = false
        panel.addSubview(statusLabel)
        panel.addSubview(errorLabel)
        panel.addSubview(cancelBtn)

        view.addSubview(zoomBadge)
        view.addSubview(panel)
        view.addSubview(rotateButton)
        view.addSubview(zoomButton)

        NSLayoutConstraint.activate([
            overlay.topAnchor.constraint(equalTo: view.topAnchor),
            overlay.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            overlay.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            overlay.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            zoomBadge.topAnchor.constraint(equalTo: safe.topAnchor, constant: 14),
            zoomBadge.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            zoomBadge.widthAnchor.constraint(greaterThanOrEqualToConstant: 56),
            zoomBadge.heightAnchor.constraint(equalToConstant: 28),

            // The two round glass buttons sit low, just above the bottom panel, where a thumb is.
            zoomButton.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 28),
            zoomButton.bottomAnchor.constraint(equalTo: panel.topAnchor, constant: -22),
            zoomButton.widthAnchor.constraint(equalToConstant: 60),
            zoomButton.heightAnchor.constraint(equalToConstant: 60),

            rotateButton.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -28),
            rotateButton.bottomAnchor.constraint(equalTo: panel.topAnchor, constant: -22),
            rotateButton.widthAnchor.constraint(equalToConstant: 60),
            rotateButton.heightAnchor.constraint(equalToConstant: 60),

            panel.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            panel.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            panel.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            statusLabel.topAnchor.constraint(equalTo: panel.topAnchor, constant: 14),
            statusLabel.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 16),
            statusLabel.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -16),

            errorLabel.topAnchor.constraint(equalTo: statusLabel.bottomAnchor, constant: 6),
            errorLabel.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 16),
            errorLabel.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -16),

            cancelBtn.topAnchor.constraint(equalTo: errorLabel.bottomAnchor, constant: 10),
            cancelBtn.centerXAnchor.constraint(equalTo: panel.centerXAnchor),
            cancelBtn.widthAnchor.constraint(equalToConstant: 140),
            cancelBtn.heightAnchor.constraint(equalToConstant: 44),
            cancelBtn.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -12),
        ])
    }

    private func setupGestures() {
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(onPinch(_:)))
        view.addGestureRecognizer(pinch)
        let tap = UITapGestureRecognizer(target: self, action: #selector(onTap(_:)))
        view.addGestureRecognizer(tap)
    }

    @objc private func onCancelTapped() {
        dismiss(animated: true)
    }

    /// One tap zooms to the level chosen in Settings, the next tap returns to 1×.
    @objc private func onZoomTapped() {
        let target: CGFloat = currentZoom >= 1.5 ? 1.0 : zoomLevel
        manualZoom = target > 1.0
        applyZoom(target, rampRate: 5)
        Haptics.light()
    }

    @objc private func onRotateTapped() {
        previewQuarterTurns = (previewQuarterTurns + 1) % 4
        applyPreviewOrientation()
    }

    @objc private func onPinch(_ gesture: UIPinchGestureRecognizer) {
        guard let device = captureDevice else { return }
        if gesture.state == .began {
            pinchStartZoom = currentZoom
        } else if gesture.state == .changed {
            let maxZ = min(device.activeFormat.videoMaxZoomFactor, 12.0)
            let next = min(max(pinchStartZoom * gesture.scale, 1.0), maxZ)
            manualZoom = next > 1.05
            applyZoom(next, rampRate: 0)
        }
    }

    @objc private func onTap(_ gesture: UITapGestureRecognizer) {
        let pt = gesture.location(in: view)
        overlay.focusPoint = pt
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { [weak self] in
            self?.overlay.focusPoint = nil
        }
        guard let device = captureDevice else { return }
        let devicePt = previewLayer.captureDevicePointConverted(fromLayerPoint: pt)
        sessionQueue.async {
            do {
                try device.lockForConfiguration()
                if device.isFocusPointOfInterestSupported {
                    device.focusPointOfInterest = devicePt
                    device.focusMode = .continuousAutoFocus
                }
                if device.isExposurePointOfInterestSupported {
                    device.exposurePointOfInterest = devicePt
                    device.exposureMode = .continuousAutoExposure
                }
                device.unlockForConfiguration()
            } catch {
                os_log("focus error: %{public}@", log: scanLog, type: .info, error.localizedDescription)
            }
        }
    }

    private func checkPermissionAndStart() {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            configureAndStartSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                DispatchQueue.main.async {
                    if granted {
                        self?.configureAndStartSession()
                    } else {
                        self?.showFailureAndClose("Camera permission is required to scan the attendance QR code.")
                    }
                }
            }
        default:
            showFailureAndClose("Camera permission denied. Enable Camera access in iOS Settings.")
        }
    }

    private func showFailureAndClose(_ message: String) {
        errorLabel.text = message
        errorLabel.isHidden = false
        DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) { [weak self] in
            self?.dismiss(animated: true)
        }
    }

    private func selectBestBackCamera() -> AVCaptureDevice? {
        let discovery = AVCaptureDevice.DiscoverySession(
            deviceTypes: [
                .builtInTripleCamera,
                .builtInDualWideCamera,
                .builtInDualCamera,
                .builtInTelephotoCamera,
                .builtInWideAngleCamera,
            ],
            mediaType: .video,
            position: .back
        )
        return discovery.devices.first ?? AVCaptureDevice.default(for: .video)
    }

    private func configureAndStartSession() {
        sessionQueue.async { [weak self] in
            guard let self else { return }
            self.session.beginConfiguration()
            if self.session.canSetSessionPreset(.hd1920x1080) {
                self.session.sessionPreset = .hd1920x1080
            } else if self.session.canSetSessionPreset(.hd1280x720) {
                self.session.sessionPreset = .hd1280x720
            }

            guard let device = self.selectBestBackCamera(),
                  let input = try? AVCaptureDeviceInput(device: device),
                  self.session.canAddInput(input) else {
                self.session.commitConfiguration()
                DispatchQueue.main.async {
                    self.showFailureAndClose("No back camera is available on this device.")
                }
                return
            }
            self.session.addInput(input)
            self.captureDevice = device

            do {
                try device.lockForConfiguration()
                if device.isFocusModeSupported(.continuousAutoFocus) {
                    device.focusMode = .continuousAutoFocus
                }
                if self.speedupCam && device.isFocusPointOfInterestSupported {
                    device.focusPointOfInterest = CGPoint(x: 0.5, y: 0.5)
                }
                if self.speedupCam && device.isExposurePointOfInterestSupported {
                    device.exposurePointOfInterest = CGPoint(x: 0.5, y: 0.5)
                }
                device.unlockForConfiguration()
            } catch {}

            let output = AVCaptureVideoDataOutput()
            output.videoSettings = [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
            ]
            output.alwaysDiscardsLateVideoFrames = true
            output.setSampleBufferDelegate(self, queue: self.decodeQueue)
            if self.session.canAddOutput(output) {
                self.session.addOutput(output)
                if let conn = output.connection(with: .video) {
                    if #available(iOS 17.0, *) {
                        if conn.isVideoRotationAngleSupported(90) {
                            conn.videoRotationAngle = 90
                        }
                    } else if conn.isVideoOrientationSupported {
                        conn.videoOrientation = .portrait
                    }
                }
            }
            self.session.commitConfiguration()
            self.session.startRunning()
            DispatchQueue.main.async {
                self.applyPreviewOrientation()
            }
        }
    }

    private func applyPreviewOrientation() {
        guard let conn = previewLayer.connection else { return }
        // An iPad may be held any way up: the preview starts level with how it is held, and the
        // rotate button still turns it from there.
        var turns = previewQuarterTurns
        if UIDevice.current.userInterfaceIdiom == .pad {
            switch view.window?.windowScene?.interfaceOrientation {
            case .landscapeRight: turns += 3
            case .landscapeLeft: turns += 1
            case .portraitUpsideDown: turns += 2
            default: break
            }
        }
        turns %= 4
        let angle = CGFloat((90 + turns * 90) % 360)
        if #available(iOS 17.0, *) {
            if conn.isVideoRotationAngleSupported(angle) {
                conn.videoRotationAngle = angle
            }
        } else if conn.isVideoOrientationSupported {
            switch turns {
            case 1: conn.videoOrientation = .landscapeLeft
            case 2: conn.videoOrientation = .portraitUpsideDown
            case 3: conn.videoOrientation = .landscapeRight
            default: conn.videoOrientation = .portrait
            }
        }
    }

    private func applyZoom(_ zoom: CGFloat, rampRate: Float) {
        guard let device = captureDevice else { return }
        let maxZ = min(device.activeFormat.videoMaxZoomFactor, 12.0)
        let clamped = min(max(zoom, 1.0), maxZ)
        currentZoom = clamped
        DispatchQueue.main.async { [weak self] in
            self?.zoomBadge.text = String(format: "%.1f×", clamped)
            self?.zoomButton.setSymbol(clamped >= 1.5 ? "minus.magnifyingglass" : "plus.magnifyingglass")
        }
        sessionQueue.async {
            do {
                try device.lockForConfiguration()
                if rampRate > 0 {
                    device.ramp(toVideoZoomFactor: clamped, withRate: rampRate)
                } else {
                    device.cancelVideoZoomRamp()
                    device.videoZoomFactor = clamped
                }
                device.unlockForConfiguration()
            } catch {}
        }
    }

    func captureOutput(
        _ output: AVCaptureOutput,
        didOutput sampleBuffer: CMSampleBuffer,
        from connection: AVCaptureConnection
    ) {
        if foundResult { return }
        decodeLock.lock()
        if isDecoding {
            decodeLock.unlock()
            return
        }
        isDecoding = true
        decodeLock.unlock()

        defer {
            decodeLock.lock()
            isDecoding = false
            decodeLock.unlock()
        }

        guard let pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }

        guard let baseAddress = CVPixelBufferGetBaseAddressOfPlane(pixelBuffer, 0) else { return }
        let width = CVPixelBufferGetWidthOfPlane(pixelBuffer, 0)
        let height = CVPixelBufferGetHeightOfPlane(pixelBuffer, 0)
        let bytesPerRow = CVPixelBufferGetBytesPerRowOfPlane(pixelBuffer, 0)
        guard width > 0, height > 0, bytesPerRow >= width else { return }

        let lumaLen = bytesPerRow * height
        let shortSide = min(width, height)
        let roiSide = max(1, Int(CGFloat(shortSide) * roiFraction))
        let roiLeft = max(0, (width - roiSide) / 2)
        let roiTop = max(0, (height - roiSide) / 2)

        decodeCount += 1
        let thorough = speedupCam || (decodeCount % 3 == 0)
        let magnified = (decodeCount % 2 == 1)

        var location = [Float](repeating: 0, count: 5)
        let ptr = baseAddress.assumingMemoryBound(to: UInt8.self)
        let decodedPtr = location.withUnsafeMutableBufferPointer { locBuf in
            npgo_ios_scan_frame(
                ptr,
                lumaLen,
                Int32(width),
                Int32(height),
                Int32(bytesPerRow),
                Int32(roiLeft),
                Int32(roiTop),
                Int32(roiSide),
                Int32(roiSide),
                thorough,
                magnified,
                enhancedDetection,
                locBuf.baseAddress,
                5
            )
        }

        if let decodedPtr {
            npgo_ios_free_rust_string(decodedPtr)
            foundResult = true
            DispatchQueue.main.async { [weak self] in
                self?.dismiss(animated: true)
            }
            return
        }

        handleLocationFeedback(location, width: width, height: height, roiSide: roiSide)
    }

    private func handleLocationFeedback(_ loc: [Float], width: Int, height: Int, roiSide: Int) {
        // A zoom chosen by hand stays as it is.
        if manualZoom { return }
        let now = CACurrentMediaTime()
        if loc[0] >= 0.5 {
            lastLocatedAt = now
            let cx = CGFloat(loc[1])
            let cy = CGFloat(loc[2])
            let side = CGFloat(loc[3])
            let short = CGFloat(min(width, height))
            let offset = max(abs(cx - CGFloat(width) / 2.0), abs(cy - CGFloat(height) / 2.0))
            if offset > short * 0.22 {
                DispatchQueue.main.async { [weak self] in
                    self?.statusLabel.text = "Move QR code closer to the center"
                }
                return
            }
            let fill = side / CGFloat(max(roiSide, 1))
            if fill > 0.01 && fill < 0.55 && (now - lastAutoZoomAt) > 0.35 {
                let ratio = min(max(0.62 / fill, 1.0), 1.8)
                if ratio > 1.12 {
                    let target = min(currentZoom * ratio, 6.0)
                    lastAutoZoomAt = now
                    applyZoom(target, rampRate: 2.5)
                    DispatchQueue.main.async { [weak self] in
                        self?.statusLabel.text = "Zooming in…"
                    }
                }
            }
        } else if (now - lastLocatedAt) > 1.2 && currentZoom > 1.05 && (now - lastAutoZoomAt) > 1.0 {
            lastAutoZoomAt = now
            applyZoom(1.0, rampRate: 2.0)
            DispatchQueue.main.async { [weak self] in
                self?.statusLabel.text = "Point camera at the class attendance QR code"
            }
        }
    }
}

@_cdecl("npgo_ios_start_scan")
public func npgo_ios_start_scan(_ enhanced: Bool, _ speedupCam: Bool, _ zoomLevel: Int32) -> Bool {
    DispatchQueue.main.async {
        presentScanner(enhanced: enhanced, speedupCam: speedupCam, zoomLevel: Int(zoomLevel), attempt: 0)
    }
    return true
}

/// Show the scanner over whatever is on screen.
///
/// A Scan button on the Lock Screen, a widget or the Action Button wakes the app and asks for the
/// scanner while it is still coming to the front (inactive, behind the unlock, or in the middle of
/// another transition). UIKit silently drops a presentation made at that moment, which is why the
/// scanner only opened from a closed app, where the request arrives much later. So it waits until
/// the app is really in front and checks that the scanner did appear, trying again if it did not.
private func presentScanner(enhanced: Bool, speedupCam: Bool, zoomLevel: Int, attempt: Int) {
    func again() {
        guard attempt < 50 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) {
            presentScanner(enhanced: enhanced, speedupCam: speedupCam, zoomLevel: zoomLevel, attempt: attempt + 1)
        }
    }
    guard UIApplication.shared.applicationState == .active, let presenter = topViewController() else {
        again()
        return
    }
    // Already up (a second request for the same thing): nothing to do.
    if presenter is QrScanViewController { return }
    // Something is sliding in or out right now: present once it has settled.
    if presenter.isBeingPresented || presenter.isBeingDismissed || presenter.transitionCoordinator != nil {
        again()
        return
    }
    let vc = QrScanViewController(enhancedDetection: enhanced, speedupCam: speedupCam, zoomLevel: zoomLevel)
    presenter.present(vc, animated: true)
    // Whatever UIKit did with it, make sure the scanner is really there.
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { [weak vc] in
        guard let vc, vc.presentingViewController == nil, !vc.isBeingPresented else { return }
        again()
    }
}


// MARK: - Round glass buttons for the scanner

/// A round button for the scanner: Apple's glass button on iOS 26, a blurred circle before.
final class ScannerGlassButton: UIButton {
    private let blur: UIVisualEffectView
    private var usesSystemGlass = false
    private var shownSymbol = ""

    /// `adaptive` follows the light or dark look of the screen it is on (the map); otherwise it
    /// is always dark glass over the camera.
    init(symbol: String, adaptive: Bool = false) {
        blur = UIVisualEffectView(
            effect: UIBlurEffect(style: adaptive ? .systemThinMaterial : .systemUltraThinMaterialDark)
        )
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        let foreground: UIColor = adaptive ? .label : .white
        if !adaptive {
            // The camera behind is always dark enough for the dark glass.
            overrideUserInterfaceStyle = .dark
        }
        tintColor = foreground
        #if compiler(>=6.2)
        if #available(iOS 26.0, *) {
            var configuration = UIButton.Configuration.glass()
            configuration.cornerStyle = .capsule
            configuration.contentInsets = .zero
            configuration.baseForegroundColor = foreground
            self.configuration = configuration
            usesSystemGlass = true
        }
        #endif
        if !usesSystemGlass {
            blur.isUserInteractionEnabled = false
            blur.clipsToBounds = true
            insertSubview(blur, at: 0)
            layer.borderWidth = 0.5
            layer.borderColor = UIColor.white.withAlphaComponent(0.28).cgColor
        }
        setSymbol(symbol)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func setSymbol(_ name: String) {
        guard name != shownSymbol else { return }
        shownSymbol = name
        let image = UIImage(
            systemName: name,
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 24, weight: .semibold)
        )
        #if compiler(>=6.2)
        if #available(iOS 26.0, *), usesSystemGlass, var configuration = self.configuration {
            configuration.image = image
            self.configuration = configuration
            return
        }
        #endif
        setImage(image, for: .normal)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard !usesSystemGlass else { return }
        blur.frame = bounds
        blur.layer.cornerRadius = bounds.height / 2
        layer.cornerRadius = bounds.height / 2
        sendSubviewToBack(blur)
    }
}
