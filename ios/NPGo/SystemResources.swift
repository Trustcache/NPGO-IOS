import CoreGraphics
import CoreText
import UIKit

// MARK: - System font and SF Symbols for the egui UI
//
// The egui UI draws its own text and icons. These two entry points hand it Apple's own:
//
//  * `npgo_ios_system_font`: the San Francisco system font as the bytes of a TrueType file. The
//    font's tables are read through CoreText and put back together into a standard font file,
//    which does not depend on being allowed to read the file from the system font folder. SF is
//    a variable font, so one file serves every weight and optical size.
//  * `npgo_ios_render_symbol`: an SF Symbol drawn into white-on-transparent RGBA pixels that
//    the UI tints and draws as an image.

// MARK: Font

private let fontLock = NSLock()
private var cachedSystemFont: Data?

/// Size of the system font file in bytes (0 when it cannot be read). With a `buffer` of at
/// least that size the file is copied into it.
@_cdecl("npgo_ios_system_font")
public func npgo_ios_system_font(
    _ buffer: UnsafeMutablePointer<UInt8>?,
    _ capacity: Int
) -> Int {
    guard let data = systemFontData() else { return 0 }
    if let buffer, capacity >= data.count {
        data.copyBytes(to: buffer, count: data.count)
    }
    return data.count
}

private func systemFontData() -> Data? {
    fontLock.lock()
    defer { fontLock.unlock() }
    if let cachedSystemFont {
        return cachedSystemFont
    }
    guard let font = CTFontCreateUIFontForLanguage(.system, 17, nil),
          let data = sfntData(from: font)
    else {
        return nil
    }
    cachedSystemFont = data
    return data
}

/// Rebuild a standalone font file from the tables CoreText holds for `font`.
private func sfntData(from font: CTFont) -> Data? {
    guard let tags = CTFontCopyAvailableTables(font, CTFontTableOptions(rawValue: 0)) else {
        return nil
    }
    var tables: [(tag: UInt32, data: Data)] = []
    for index in 0..<CFArrayGetCount(tags) {
        guard let raw = CFArrayGetValueAtIndex(tags, index) else { continue }
        let tag = UInt32(truncatingIfNeeded: UInt(bitPattern: raw))
        guard let table = CTFontCopyTable(font, CTFontTableTag(tag), CTFontTableOptions(rawValue: 0))
        else {
            continue
        }
        tables.append((tag: tag, data: table as Data))
    }
    guard !tables.isEmpty else { return nil }
    tables.sort { $0.tag < $1.tag }

    let glyf: UInt32 = 0x676C_7966  // 'glyf'
    let truetype = tables.contains { $0.tag == glyf }
    let version: UInt32 = truetype ? 0x0001_0000 : 0x4F54_544F  // 0x00010000 or 'OTTO'

    let count = tables.count
    var searchRange = 1
    var entrySelector = 0
    while searchRange * 2 <= count {
        searchRange *= 2
        entrySelector += 1
    }
    searchRange *= 16
    let rangeShift = count * 16 - searchRange

    var out = Data()
    func put32(_ value: UInt32) {
        out.append(UInt8((value >> 24) & 0xFF))
        out.append(UInt8((value >> 16) & 0xFF))
        out.append(UInt8((value >> 8) & 0xFF))
        out.append(UInt8(value & 0xFF))
    }
    func put16(_ value: Int) {
        out.append(UInt8((value >> 8) & 0xFF))
        out.append(UInt8(value & 0xFF))
    }
    put32(version)
    put16(count)
    put16(searchRange)
    put16(entrySelector)
    put16(rangeShift)

    var offset = 12 + 16 * count
    for table in tables {
        put32(table.tag)
        put32(0)  // checksum: readers do not verify it
        put32(UInt32(truncatingIfNeeded: offset))
        put32(UInt32(truncatingIfNeeded: table.data.count))
        offset += (table.data.count + 3) & ~3
    }
    for table in tables {
        out.append(table.data)
        let padding = (4 - table.data.count % 4) % 4
        if padding > 0 {
            out.append(contentsOf: [UInt8](repeating: 0, count: padding))
        }
    }
    return out
}

// MARK: SF Symbols

private let symbolWeights: [UIImage.SymbolWeight] = [
    .ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black,
]

/// Draw the SF Symbol `name` as white-on-transparent premultiplied RGBA. Returns false when
/// there is no such symbol. With a null `buffer` only the pixel size is reported (through
/// `outWidth` and `outHeight`); otherwise the pixels are written when `capacity` allows.
@_cdecl("npgo_ios_render_symbol")
public func npgo_ios_render_symbol(
    _ name: UnsafePointer<CChar>?,
    _ pointSize: Float,
    _ weight: Int32,
    _ scale: Float,
    _ buffer: UnsafeMutablePointer<UInt8>?,
    _ capacity: Int,
    _ outWidth: UnsafeMutablePointer<Int32>?,
    _ outHeight: UnsafeMutablePointer<Int32>?
) -> Bool {
    guard let name, pointSize > 0, scale > 0 else { return false }
    let weightIndex = min(max(Int(weight), 0), symbolWeights.count - 1)
    let configuration = UIImage.SymbolConfiguration(
        pointSize: CGFloat(pointSize),
        weight: symbolWeights[weightIndex]
    )
    guard let symbol = UIImage(systemName: String(cString: name), withConfiguration: configuration)
    else {
        return false
    }
    let white = symbol.withTintColor(.white, renderingMode: .alwaysOriginal)
    let format = UIGraphicsImageRendererFormat()
    format.scale = CGFloat(scale)
    format.opaque = false
    let size = symbol.size
    guard size.width > 0, size.height > 0 else { return false }
    let rendered = UIGraphicsImageRenderer(size: size, format: format).image { _ in
        white.draw(in: CGRect(origin: .zero, size: size))
    }
    guard let image = rendered.cgImage else { return false }
    let width = image.width
    let height = image.height
    outWidth?.pointee = Int32(width)
    outHeight?.pointee = Int32(height)
    guard let buffer else { return true }
    let bytes = width * height * 4
    guard capacity >= bytes else { return false }
    memset(buffer, 0, bytes)
    guard let context = CGContext(
        data: buffer,
        width: width,
        height: height,
        bitsPerComponent: 8,
        bytesPerRow: width * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else {
        return false
    }
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    return true
}
