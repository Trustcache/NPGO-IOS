import PhotosUI
import UIKit

// Profile picture for the More page: pick a photo (the system picker needs no permission), move
// and zoom it inside a circle, then save it as a small square PNG next to the app's other data.
// Rust shows the saved file in the profile circle.

private let profilePictureFile = "profile.png"
private let profilePictureSide: CGFloat = 512

@_cdecl("npgo_ios_pick_profile_picture")
public func npgo_ios_pick_profile_picture() -> Bool {
    DispatchQueue.main.async { ProfilePictureFlow.shared.start() }
    return true
}

@_cdecl("npgo_ios_remove_profile_picture")
public func npgo_ios_remove_profile_picture() -> Bool {
    DispatchQueue.main.async { ProfilePictureFlow.removeSaved() }
    return true
}

final class ProfilePictureFlow: NSObject, PHPickerViewControllerDelegate {
    static let shared = ProfilePictureFlow()

    private static var fileURL: URL? {
        appSupportDir()?.appendingPathComponent(profilePictureFile)
    }

    static func removeSaved() {
        if let url = fileURL {
            try? FileManager.default.removeItem(at: url)
        }
        npgo_ios_on_profile_picture_changed()
    }

    /// The first step: Choose photo / Remove photo.
    func start() {
        guard let presenter = topViewController() else { return }
        let sheet = UIAlertController(title: "Profile picture", message: nil, preferredStyle: .actionSheet)
        sheet.addAction(UIAlertAction(title: "Choose Photo…", style: .default) { [weak self] _ in
            self?.presentPicker()
        })
        if let url = ProfilePictureFlow.fileURL, FileManager.default.fileExists(atPath: url.path) {
            sheet.addAction(UIAlertAction(title: "Remove Photo", style: .destructive) { _ in
                ProfilePictureFlow.removeSaved()
            })
        }
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        if let popover = sheet.popoverPresentationController {
            popover.sourceView = presenter.view
            popover.sourceRect = CGRect(x: presenter.view.bounds.midX, y: presenter.view.bounds.midY, width: 1, height: 1)
            popover.permittedArrowDirections = []
        }
        presenter.present(sheet, animated: true)
    }

    private func presentPicker() {
        guard let presenter = topViewController() else { return }
        var configuration = PHPickerConfiguration()
        configuration.filter = .images
        configuration.selectionLimit = 1
        let picker = PHPickerViewController(configuration: configuration)
        picker.delegate = self
        presenter.present(picker, animated: true)
    }

    // MARK: PHPickerViewControllerDelegate

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true) {
            guard let provider = results.first?.itemProvider, provider.canLoadObject(ofClass: UIImage.self) else {
                return
            }
            provider.loadObject(ofClass: UIImage.self) { object, _ in
                DispatchQueue.main.async {
                    guard let image = object as? UIImage,
                          let prepared = image.preparedForCropping(maxSide: 2048),
                          let presenter = topViewController()
                    else { return }
                    let crop = ProfileCropViewController(image: prepared)
                    crop.onFinish = { data in
                        guard let data, let url = ProfilePictureFlow.fileURL else { return }
                        do {
                            try data.write(to: url, options: .atomic)
                        } catch {
                            return
                        }
                        npgo_ios_on_profile_picture_changed()
                    }
                    crop.modalPresentationStyle = .fullScreen
                    presenter.present(crop, animated: true)
                }
            }
        }
    }
}

private extension UIImage {
    /// Upright, at most `maxSide` points on the long edge, scale 1: what the crop screen shows.
    func preparedForCropping(maxSide: CGFloat) -> UIImage? {
        let longest = max(size.width, size.height)
        guard longest > 0 else { return nil }
        let factor = min(1, maxSide / longest)
        let target = CGSize(width: (size.width * factor).rounded(), height: (size.height * factor).rounded())
        guard target.width >= 1, target.height >= 1 else { return nil }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        return UIGraphicsImageRenderer(size: target, format: format).image { _ in
            draw(in: CGRect(origin: .zero, size: target))
        }
    }
}

/// Dark layer with a round window; the picture shows through the window.
private final class CropMaskView: UIView {
    var hole = CGRect.zero {
        didSet { setNeedsDisplay() }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        backgroundColor = .clear
        isUserInteractionEnabled = false
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        context.setFillColor(UIColor.black.withAlphaComponent(0.62).cgColor)
        context.fill(bounds)
        context.setBlendMode(.clear)
        context.fillEllipse(in: hole)
        context.setBlendMode(.normal)
        context.setStrokeColor(UIColor.white.withAlphaComponent(0.85).cgColor)
        context.setLineWidth(1.5)
        context.strokeEllipse(in: hole.insetBy(dx: 0.75, dy: 0.75))
    }
}

/// "Move and Scale": drag and pinch the picture under a circle, then Save.
final class ProfileCropViewController: UIViewController, UIScrollViewDelegate {
    var onFinish: ((Data?) -> Void)?

    private let image: UIImage
    private let scrollView = UIScrollView()
    private let imageView: UIImageView
    private let mask = CropMaskView()
    private let titleLabel = UILabel()
    private let cancelButton = UIButton(type: .system)
    private let saveButton = UIButton(type: .system)
    private var cropRect = CGRect.zero
    private var configuredFor = CGSize.zero

    init(image: UIImage) {
        self.image = image
        imageView = UIImageView(image: image)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        overrideUserInterfaceStyle = .dark

        scrollView.delegate = self
        scrollView.showsHorizontalScrollIndicator = false
        scrollView.showsVerticalScrollIndicator = false
        scrollView.contentInsetAdjustmentBehavior = .never
        scrollView.bouncesZoom = true
        scrollView.addSubview(imageView)
        view.addSubview(scrollView)
        view.addSubview(mask)

        titleLabel.text = "Move and Scale"
        titleLabel.font = UIFont.systemFont(ofSize: 17, weight: .semibold)
        titleLabel.textColor = .white
        titleLabel.textAlignment = .center
        view.addSubview(titleLabel)

        cancelButton.setTitle("Cancel", for: .normal)
        cancelButton.titleLabel?.font = UIFont.systemFont(ofSize: 17)
        cancelButton.addTarget(self, action: #selector(cancel), for: .touchUpInside)
        view.addSubview(cancelButton)

        saveButton.setTitle("Save", for: .normal)
        saveButton.titleLabel?.font = UIFont.systemFont(ofSize: 17, weight: .semibold)
        saveButton.addTarget(self, action: #selector(save), for: .touchUpInside)
        view.addSubview(saveButton)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let bounds = view.bounds
        let side = max(120, min(bounds.width, bounds.height) - 48)
        cropRect = CGRect(
            x: (bounds.width - side) / 2,
            y: (bounds.height - side) / 2,
            width: side,
            height: side
        )
        scrollView.frame = bounds
        mask.frame = bounds
        mask.hole = cropRect

        let top = view.safeAreaInsets.top + 8
        cancelButton.sizeToFit()
        saveButton.sizeToFit()
        cancelButton.frame.origin = CGPoint(x: 20, y: top)
        saveButton.frame.origin = CGPoint(x: bounds.width - 20 - saveButton.frame.width, y: top)
        titleLabel.frame = CGRect(x: 90, y: top, width: bounds.width - 180, height: cancelButton.frame.height)

        // Fit the picture once per size, so a rotation does not throw away the person's framing.
        if configuredFor != bounds.size {
            configuredFor = bounds.size
            configureZoom()
        } else {
            scrollView.contentInset = insetForCrop()
        }
    }

    private func insetForCrop() -> UIEdgeInsets {
        UIEdgeInsets(
            top: cropRect.minY,
            left: cropRect.minX,
            bottom: view.bounds.height - cropRect.maxY,
            right: view.bounds.width - cropRect.maxX
        )
    }

    private func configureZoom() {
        let size = image.size
        guard size.width > 0, size.height > 0 else { return }
        imageView.frame = CGRect(origin: .zero, size: size)
        scrollView.zoomScale = 1
        scrollView.contentSize = size
        let fill = max(cropRect.width / size.width, cropRect.height / size.height)
        scrollView.minimumZoomScale = fill
        scrollView.maximumZoomScale = max(fill * 8, 1)
        scrollView.zoomScale = fill
        scrollView.contentInset = insetForCrop()
        // Centre the picture in the circle.
        scrollView.contentOffset = CGPoint(
            x: (size.width * fill - cropRect.width) / 2 - cropRect.minX,
            y: (size.height * fill - cropRect.height) / 2 - cropRect.minY
        )
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? {
        imageView
    }

    @objc private func cancel() {
        let finish = onFinish
        dismiss(animated: true) { finish?(nil) }
    }

    @objc private func save() {
        let data = renderCrop()
        let finish = onFinish
        dismiss(animated: true) { finish?(data) }
    }

    /// The part of the picture inside the circle's square, as a PNG.
    private func renderCrop() -> Data? {
        let zoom = scrollView.zoomScale
        guard zoom > 0 else { return nil }
        let originX = (scrollView.contentOffset.x + cropRect.minX) / zoom
        let originY = (scrollView.contentOffset.y + cropRect.minY) / zoom
        let sideInImage = cropRect.width / zoom
        guard sideInImage > 0 else { return nil }
        let k = profilePictureSide / sideInImage
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        let output = CGSize(width: profilePictureSide, height: profilePictureSide)
        let rendered = UIGraphicsImageRenderer(size: output, format: format).image { _ in
            image.draw(in: CGRect(
                x: -originX * k,
                y: -originY * k,
                width: image.size.width * k,
                height: image.size.height * k
            ))
        }
        return rendered.pngData()
    }
}
