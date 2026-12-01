import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// The design is drawn in top-left 1024 × 1024 coordinates. Launchers provide
/// the mask on iOS; the macOS artwork includes a clear surround for the Dock.
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!

func color(_ hex: UInt32) -> CGColor {
    CGColor(
        red: CGFloat((hex >> 16) & 255) / 255,
        green: CGFloat((hex >> 8) & 255) / 255,
        blue: CGFloat(hex & 255) / 255,
        alpha: 1
    )
}

func rounded(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat, _ radius: CGFloat) -> CGPath {
    CGPath(
        roundedRect: CGRect(x: x, y: y, width: width, height: height),
        cornerWidth: radius,
        cornerHeight: radius,
        transform: nil
    )
}

func fill(_ path: CGPath, _ hex: UInt32, in context: CGContext) {
    context.setFillColor(color(hex))
    context.addPath(path)
    context.fillPath()
}

func renderArtwork(in context: CGContext) {
    let background = CGGradient(
        colorsSpace: colorSpace,
        colors: [color(0x263D5F), color(0x111B38)] as CFArray,
        locations: [0, 1]
    )!
    context.drawLinearGradient(
        background,
        start: CGPoint(x: 170, y: 60),
        end: CGPoint(x: 870, y: 970),
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    )

    // Back card = second library. The shifted front card carries the photo.
    fill(rounded(376, 254, 402, 314, 60), 0x62E1CA, in: context)
    fill(rounded(414, 292, 326, 238, 31), 0x173C54, in: context)
    fill(rounded(244, 382, 420, 318, 58), 0x132543, in: context)
    fill(rounded(244, 366, 420, 318, 58), 0xF3F6EE, in: context)

    let photo = rounded(281, 404, 346, 242, 30)
    context.saveGState()
    context.addPath(photo)
    context.clip()
    context.setFillColor(color(0xAAC8EB))
    context.fill(CGRect(x: 281, y: 404, width: 346, height: 242))
    context.setFillColor(color(0xFFCF7D))
    context.fillEllipse(in: CGRect(x: 492, y: 438, width: 69, height: 69))

    let hills = CGMutablePath()
    hills.move(to: CGPoint(x: 279, y: 579))
    hills.addLine(to: CGPoint(x: 388, y: 483))
    hills.addQuadCurve(to: CGPoint(x: 414, y: 483), control: CGPoint(x: 401, y: 472))
    hills.addLine(to: CGPoint(x: 498, y: 564))
    hills.addLine(to: CGPoint(x: 541, y: 526))
    hills.addQuadCurve(to: CGPoint(x: 565, y: 526), control: CGPoint(x: 554, y: 515))
    hills.addLine(to: CGPoint(x: 630, y: 583))
    hills.addLine(to: CGPoint(x: 630, y: 650))
    hills.addLine(to: CGPoint(x: 279, y: 650))
    hills.closeSubpath()
    fill(hills, 0x305A78, in: context)
    context.restoreGState()

    // One bold curved arrow survives reduction to toolbar-size thumbnails.
    let route = CGMutablePath()
    route.move(to: CGPoint(x: 444, y: 755))
    route.addLine(to: CGPoint(x: 635, y: 755))
    route.addQuadCurve(to: CGPoint(x: 744, y: 646), control: CGPoint(x: 744, y: 755))
    route.addLine(to: CGPoint(x: 744, y: 624))
    route.move(to: CGPoint(x: 703, y: 662))
    route.addLine(to: CGPoint(x: 744, y: 621))
    route.addLine(to: CGPoint(x: 785, y: 662))
    context.addPath(route)
    context.setLineWidth(32)
    context.setLineCap(.round)
    context.setLineJoin(.round)
    context.setStrokeColor(color(0x62E1CA))
    context.strokePath()
}

func writeIcon(_ size: Int, mac: Bool, to url: URL) throws {
    let alpha: CGImageAlphaInfo = mac ? .premultipliedLast : .noneSkipLast
    let context = CGContext(
        data: nil,
        width: size,
        height: size,
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: colorSpace,
        bitmapInfo: alpha.rawValue
    )!
    let scale = CGFloat(size) / 1024
    context.translateBy(x: 0, y: CGFloat(size))
    context.scaleBy(x: scale, y: -scale)
    if mac {
        context.addPath(rounded(100, 100, 824, 824, 185))
        context.clip()
        context.translateBy(x: 100, y: 100)
        context.scaleBy(x: 824.0 / 1024.0, y: 824.0 / 1024.0)
    }
    renderArtwork(in: context)
    let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(destination, context.makeImage()!, nil)
    guard CGImageDestinationFinalize(destination) else {
        throw CocoaError(.fileWriteUnknown, userInfo: [NSURLErrorKey: url])
    }
}

let root = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? ".", isDirectory: true)
let ios = root.appendingPathComponent("Resources/iOS/Assets.xcassets/AppIcon.appiconset")
let mac = root.appendingPathComponent("Resources/macOS/Assets.xcassets/AppIcon.appiconset")
try writeIcon(1024, mac: false, to: ios.appendingPathComponent("Icon-1024.png"))
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let name = "Icon-\(points)@\(scale)x.png"
        try writeIcon(points * scale, mac: true, to: mac.appendingPathComponent(name))
    }
}
