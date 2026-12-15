import UIKit
import ImageIO

// MARK: - The attendance animation preview in Settings
//
// A phone-shaped miniature of the Attendance page splash, drawn with Core Animation: the
// picture in its accent frame at the size, zoom and position being edited, with the four
// corner ribbons. Pinching resizes the bundled animation, or zooms a custom picture; dragging
// moves a zoomed custom picture. Rust sends the picture's bytes (npgo_ios_set_native_settings_
// preview); everything else comes from the Settings state.

@_cdecl("npgo_ios_set_native_settings_preview")
public func npgo_ios_set_native_settings_preview(_ data: UnsafePointer<UInt8>?, _ length: Int, _ key: UInt64) {
    guard let data, length > 0 else { return }
    let bytes = Data(bytes: data, count: length)
    DispatchQueue.main.async { SplashFrames.shared.load(bytes, key: key) }
}

extension Notification.Name {
    static let npgoSplashFramesChanged = Notification.Name("npgoSplashFramesChanged")
}

/// The decoded frames of the picture being previewed.
final class SplashFrames {
    static let shared = SplashFrames()

    private(set) var images: [CGImage] = []
    /// Cumulative end time of each frame in seconds.
    private(set) var ends: [Double] = []
    private(set) var key: UInt64?
    private var wantedKey: UInt64?

    var size: CGSize {
        guard let first = images.first else { return CGSize(width: 1, height: 1) }
        return CGSize(width: first.width, height: first.height)
    }

    func load(_ data: Data, key newKey: UInt64) {
        guard newKey != key, newKey != wantedKey else { return }
        wantedKey = newKey
        DispatchQueue.global(qos: .userInitiated).async {
            let decoded = SplashFrames.decode(data)
            DispatchQueue.main.async {
                guard self.wantedKey == newKey else { return }
                self.images = decoded.images
                self.ends = decoded.ends
                self.key = newKey
                NotificationCenter.default.post(name: .npgoSplashFramesChanged, object: nil)
            }
        }
    }

    private static func decode(_ data: Data) -> (images: [CGImage], ends: [Double]) {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return ([], []) }
        let count = CGImageSourceGetCount(source)
        var images: [CGImage] = []
        var ends: [Double] = []
        var elapsed = 0.0
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 720,
        ]
        for index in 0..<count {
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary) else {
                continue
            }
            var delay = 0.1
            if let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any],
               let gif = properties[kCGImagePropertyGIFDictionary] as? [CFString: Any] {
                if let unclamped = (gif[kCGImagePropertyGIFUnclampedDelayTime] as? NSNumber)?.doubleValue, unclamped > 0 {
                    delay = unclamped
                } else if let clamped = (gif[kCGImagePropertyGIFDelayTime] as? NSNumber)?.doubleValue, clamped > 0 {
                    delay = clamped
                }
            }
            elapsed += max(delay, 0.02)
            images.append(image)
            ends.append(elapsed)
        }
        return (images, ends)
    }
}

/// Keeps a CADisplayLink from retaining the view that owns it.
private final class WeakDisplayLinkTarget: NSObject {
    weak var owner: SplashPreviewView?
    @objc func tick() { owner?.tick() }
}

final class SplashPreviewView: UIView, UIGestureRecognizerDelegate {
    /// The size of the real Attendance page's splash area, so proportions match.
    var stage = CGSize(width: 390, height: 640) { didSet { setNeedsLayout() } }
    var accent = UIColor.systemBlue { didSet { setNeedsLayout() } }
    var customPicture = false { didSet { setNeedsLayout() } }
    var scalePercent = 100 { didSet { setNeedsLayout() } }
    var zoomPercent = 100 { didSet { setNeedsLayout() } }
    var panX = 0 { didSet { setNeedsLayout() } }
    var panY = 0 { didSet { setNeedsLayout() } }

    var onBegin: (() -> Void)?
    var onChange: ((_ key: String, _ value: Int) -> Void)?
    var onEnd: (() -> Void)?

    private let bezel = UIView()
    private let screen = UIView()
    private let card = UIView()
    private let picture = CALayer()
    private var ribbons: [RibbonView] = []
    private var link: CADisplayLink?
    private var shownFrame = -1
    private var pinchStart = 100
    private var panLast = CGPoint.zero
    private var ribbonKey = ""

    override init(frame: CGRect) {
        super.init(frame: frame)
        screen.clipsToBounds = true
        screen.layer.cornerRadius = 14
        card.layer.cornerCurve = .continuous
        picture.masksToBounds = true
        picture.contentsGravity = .resize
        card.layer.addSublayer(picture)
        screen.addSubview(card)
        for _ in 0..<4 {
            let ribbon = RibbonView()
            ribbons.append(ribbon)
            screen.addSubview(ribbon)
        }
        bezel.isUserInteractionEnabled = false
        bezel.layer.borderWidth = 9
        bezel.layer.borderColor = UIColor(white: 28.0 / 255.0, alpha: 1).cgColor
        bezel.layer.cornerRadius = 18
        bezel.layer.cornerCurve = .continuous
        addSubview(screen)
        addSubview(bezel)

        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(pinched(_:)))
        pinch.delegate = self
        addGestureRecognizer(pinch)
        let pan = UIPanGestureRecognizer(target: self, action: #selector(panned(_:)))
        pan.delegate = self
        addGestureRecognizer(pan)
        NotificationCenter.default.addObserver(
            self, selector: #selector(framesChanged), name: .npgoSplashFramesChanged, object: nil
        )
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    deinit {
        NotificationCenter.default.removeObserver(self)
        link?.invalidate()
    }

    // MARK: Layout

    override func layoutSubviews() {
        super.layoutSubviews()
        let screenRect = bounds.insetBy(dx: 5, dy: 5)
        guard screenRect.width > 4, screenRect.height > 4 else { return }
        bezel.frame = bounds
        screen.frame = screenRect
        screen.backgroundColor = accent.withAlphaComponent(0.07)
        let local = CGRect(origin: .zero, size: screenRect.size)
        let factor = screenRect.width / max(stage.width, 1)

        // The picture, fitted into a box relative to the stage and clipped by the screen.
        let scale = CGFloat(min(max(scalePercent, 30), 250)) / 100
        let box = CGSize(
            width: max(local.width * 0.62 * scale, 1),
            height: max(local.height * 0.55 * scale, 1)
        )
        let imageSize = SplashFrames.shared.size
        let aspect = imageSize.width / max(imageSize.height, 1)
        let size: CGSize = aspect >= box.width / box.height
            ? CGSize(width: box.width, height: box.width / aspect)
            : CGSize(width: box.height * aspect, height: box.height)
        let radius = min(max((18 * factor).rounded(), 2), 18)
        card.frame = CGRect(
            x: local.midX - size.width / 2, y: local.midY - size.height / 2,
            width: size.width, height: size.height
        )
        card.layer.cornerRadius = radius
        card.layer.borderWidth = max(2 * factor, 1)
        card.layer.borderColor = accent.cgColor
        card.layer.shadowColor = accent.cgColor
        card.layer.shadowOpacity = 0.45
        card.layer.shadowRadius = 14 * factor
        card.layer.shadowOffset = CGSize(width: 0, height: 8 * factor)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.frame = card.bounds
        picture.cornerRadius = radius
        picture.contentsRect = cropRect()
        CATransaction.commit()
        if shownFrame < 0 {
            showFrame(0)
        }
        layoutRibbons(in: local, factor: factor)
    }

    /// The part of the picture shown inside the frame: a zoomed custom picture is cropped around
    /// its (panned) centre and never stretched; the bundled animation always shows whole.
    private func cropRect() -> CGRect {
        guard customPicture else { return CGRect(x: 0, y: 0, width: 1, height: 1) }
        let zoom = CGFloat(min(max(zoomPercent, 100), 250)) / 100
        let half = 0.5 / zoom
        let slack = 0.5 - 0.5 / zoom
        let panX = CGFloat(min(max(self.panX, -100), 100)) / 100
        let panY = CGFloat(min(max(self.panY, -100), 100)) / 100
        let centerX = 0.5 + panX * slack
        let centerY = 0.5 + panY * slack
        return CGRect(x: centerX - half, y: centerY - half, width: half * 2, height: half * 2)
    }

    private func layoutRibbons(in rect: CGRect, factor: CGFloat) {
        let s = CGFloat(0.7071068)
        let inset = min(max(min(rect.width, rect.height) * 0.2, 56 * factor), 110 * factor)
        let font = UIFont.systemFont(ofSize: 12 * factor, weight: .bold)
        let unit = "NPGO RUST  \u{2022}  "
        let spacing = max((unit as NSString).size(withAttributes: [.font: font]).width, 1)
        let halfWidth = font.lineHeight * 0.5 + 7 * factor
        let reach = inset + halfWidth * 2
        let units = Int((reach * 2 / spacing).rounded(.up)) + 1
        // (corner, inward, read, sign): the four bands circulate clockwise around the screen.
        let corners: [(CGPoint, CGVector, CGVector, CGFloat)] = [
            (CGPoint(x: rect.minX, y: rect.minY), CGVector(dx: s, dy: s), CGVector(dx: s, dy: -s), 1),
            (CGPoint(x: rect.maxX, y: rect.minY), CGVector(dx: -s, dy: s), CGVector(dx: s, dy: s), 1),
            (CGPoint(x: rect.maxX, y: rect.maxY), CGVector(dx: -s, dy: -s), CGVector(dx: s, dy: -s), -1),
            (CGPoint(x: rect.minX, y: rect.maxY), CGVector(dx: s, dy: -s), CGVector(dx: s, dy: s), -1),
        ]
        let key = "\(Int(spacing * 100))-\(units)-\(Int(factor * 1000))-\(Int(rect.width))"
        let rebuild = key != ribbonKey
        ribbonKey = key
        for (index, corner) in corners.enumerated() {
            let ribbon = ribbons[index]
            let centre = CGPoint(x: corner.0.x + corner.1.dx * inset, y: corner.0.y + corner.1.dy * inset)
            ribbon.transform = .identity
            ribbon.bounds = CGRect(x: 0, y: 0, width: reach * 2, height: halfWidth * 2)
            ribbon.center = centre
            ribbon.backgroundColor = accent
            ribbon.transform = CGAffineTransform(rotationAngle: atan2(corner.2.dy, corner.2.dx))
            ribbon.setText(
                String(repeating: unit, count: units * 2 + 1), font: font, width: spacing * CGFloat(units * 2 + 1),
                spacing: spacing, sign: corner.3, pointsPerSecond: 34 * factor, rebuild: rebuild
            )
        }
    }

    // MARK: Frames

    @objc private func framesChanged() {
        shownFrame = -1
        setNeedsLayout()
        updateLink()
    }

    private func showFrame(_ index: Int) {
        let images = SplashFrames.shared.images
        guard index >= 0, index < images.count, index != shownFrame else { return }
        shownFrame = index
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = images[index]
        CATransaction.commit()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        updateLink()
        // Core Animation drops a layer's animations when it leaves the screen.
        ribbonKey = ""
        setNeedsLayout()
    }

    private func updateLink() {
        let animated = window != nil && SplashFrames.shared.images.count > 1
        if animated, link == nil {
            let target = WeakDisplayLinkTarget()
            target.owner = self
            let created = CADisplayLink(target: target, selector: #selector(WeakDisplayLinkTarget.tick))
            created.preferredFramesPerSecond = 30
            created.add(to: .main, forMode: .common)
            link = created
        } else if !animated, let link {
            link.invalidate()
            self.link = nil
        }
    }

    fileprivate func tick() {
        let frames = SplashFrames.shared
        guard let total = frames.ends.last, total > 0 else { return }
        let time = CACurrentMediaTime().truncatingRemainder(dividingBy: total)
        let index = frames.ends.firstIndex(where: { time < $0 }) ?? 0
        showFrame(index)
    }

    // MARK: Gestures

    @objc private func pinched(_ gesture: UIPinchGestureRecognizer) {
        switch gesture.state {
        case .began:
            pinchStart = customPicture ? zoomPercent : scalePercent
            onBegin?()
        case .changed:
            let range = customPicture ? 100...250 : 30...250
            let value = min(max(Int((CGFloat(pinchStart) * gesture.scale).rounded()), range.lowerBound), range.upperBound)
            if customPicture {
                zoomPercent = value
            } else {
                scalePercent = value
            }
            onChange?(customPicture ? "zoom" : "scale", value)
        case .ended, .cancelled, .failed:
            onEnd?()
        default:
            break
        }
    }

    @objc private func panned(_ gesture: UIPanGestureRecognizer) {
        switch gesture.state {
        case .began:
            panLast = .zero
            onBegin?()
        case .changed:
            let translation = gesture.translation(in: self)
            let delta = CGPoint(x: translation.x - panLast.x, y: translation.y - panLast.y)
            panLast = translation
            let zoom = max(CGFloat(zoomPercent) / 100, 1)
            let slack = 0.5 - 0.5 / zoom
            guard slack > 0.0001 else { return }
            let width = max(screen.bounds.width, 1)
            let height = max(screen.bounds.height, 1)
            // Dragging right moves the visible window left, so the crop centre goes the other way.
            let nextX = CGFloat(panX) + (-delta.x / width / zoom) / slack * 100
            let nextY = CGFloat(panY) + (-delta.y / height / zoom) / slack * 100
            panX = Int(min(max(nextX, -100), 100).rounded())
            panY = Int(min(max(nextY, -100), 100).rounded())
            onChange?("pan_x", panX)
            onChange?("pan_y", panY)
        case .ended, .cancelled, .failed:
            onEnd?()
        default:
            break
        }
    }

    override func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        if gestureRecognizer is UIPanGestureRecognizer {
            // A plain drag only moves a zoomed custom picture; otherwise the list scrolls.
            return customPicture && zoomPercent > 100
        }
        return true
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
        gestureRecognizer is UIPinchGestureRecognizer && other is UIPanGestureRecognizer
    }
}

/// One diagonal band across a corner, with its text sliding along it.
private final class RibbonView: UIView {
    private let label = UILabel()

    override init(frame: CGRect) {
        super.init(frame: frame)
        clipsToBounds = true
        isUserInteractionEnabled = false
        label.textColor = .white
        label.numberOfLines = 1
        label.lineBreakMode = .byClipping
        addSubview(label)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func setText(_ text: String, font: UIFont, width: CGFloat, spacing: CGFloat, sign: CGFloat, pointsPerSecond: CGFloat, rebuild: Bool) {
        if label.text != text || label.font != font {
            label.text = text
            label.font = font
        }
        label.frame = CGRect(
            x: bounds.midX - width / 2, y: 0, width: width, height: bounds.height
        )
        label.textAlignment = .left
        guard rebuild || label.layer.animation(forKey: "slide") == nil else { return }
        label.layer.removeAnimation(forKey: "slide")
        let slide = CABasicAnimation(keyPath: "transform.translation.x")
        slide.fromValue = 0
        slide.toValue = sign * spacing
        slide.duration = Double(spacing / max(pointsPerSecond, 1))
        slide.repeatCount = .infinity
        slide.timingFunction = CAMediaTimingFunction(name: .linear)
        label.layer.add(slide, forKey: "slide")
    }
}
