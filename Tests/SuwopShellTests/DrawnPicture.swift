import CoreGraphics
import CoreText
import Foundation
import Testing

struct DrawnPicture {
    let context: CGContext

    init(width: Int = 1024, height: Int = 768, gray: CGFloat = 1) throws {
        context = try #require(CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        context.setFillColor(gray: gray, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    }

    func write(_ lines: [String], size: CGFloat = 48) {
        let font = CTFontCreateWithName("HiraginoSans-W4" as CFString, size, nil)
        for (row, line) in lines.enumerated() {
            let text = NSAttributedString(
                string: line,
                attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font]
            )
            context.textPosition = CGPoint(x: size, y: CGFloat(context.height) - size * 1.8 * CGFloat(row + 1))
            CTLineDraw(CTLineCreateWithAttributedString(text), context)
        }
    }

    func image() throws -> CGImage {
        try #require(context.makeImage())
    }
}
