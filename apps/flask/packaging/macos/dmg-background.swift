// Draws the .dmg window background in the "Bancada" colours (ADR-0012), read from
// src/shared_kernel/theme.rs so the installer follows the app. Writes <out>.png and <out>@2x.png.
// Run from apps/flask: swift packaging/macos/dmg-background.swift <out> <w> <h> <icon> <icon y> <flask x> <apps x>
import AppKit

func die(_ message: String) -> Never {
    FileHandle.standardError.write(("dmg-background: " + message + "\n").data(using: .utf8)!)
    exit(1)
}

let args = CommandLine.arguments
let numbers = args.dropFirst(2).compactMap { Double($0) }.map { CGFloat($0) }
guard args.count == 8, numbers.count == 6 else {
    die("uso: dmg-background.swift <saída> <largura> <altura> <ícone> <y dos ícones> <x do Flask> <x de Applications>")
}
let (out, w, h, icon, iconY, flaskX, appsX) = (args[1], numbers[0], numbers[1], numbers[2], numbers[3], numbers[4], numbers[5])

guard let theme = try? String(contentsOfFile: "src/shared_kernel/theme.rs", encoding: .utf8) else { die("theme.rs não encontrado") }
func token(_ name: String) -> NSColor {
    let pattern = "pub const \(name): Color32 = Color32::from_rgb\\(0x(\\w\\w), 0x(\\w\\w), 0x(\\w\\w)\\)"
    let re = try! NSRegularExpression(pattern: pattern)
    guard let m = re.firstMatch(in: theme, range: NSRange(theme.startIndex..., in: theme)) else {
        die("theme.rs não define \(name)")
    }
    let c = (1...3).map { CGFloat(Int(theme[Range(m.range(at: $0), in: theme)!], radix: 16)!) / 255 }
    return NSColor(srgbRed: c[0], green: c[1], blue: c[2], alpha: 1)
}
let (bg, border) = (token("BG"), token("BORDER"))
let (heading, ink, muted, accent) = (token("HEADING"), token("TEXT"), token("MUTED"), token("ACCENT"))

let interURL = URL(fileURLWithPath: "assets/fonts/Inter.ttf")
guard let inter = (CTFontManagerCreateFontDescriptorsFromURL(interURL as CFURL) as? [CTFontDescriptor])?.first else {
    die("assets/fonts/Inter.ttf não carregou")
}
func font(_ size: CGFloat, weight: CGFloat) -> NSFont {
    let wght = 0x7767_6874 // 'wght'
    return CTFontCreateWithFontDescriptor(CTFontDescriptorCreateCopyWithVariation(inter, wght as CFNumber, weight), size, nil)
}
func text(_ s: String, x: CGFloat, y: CGFloat, size: CGFloat, weight: CGFloat, color: NSColor) {
    NSAttributedString(string: s, attributes: [.font: font(size, weight: weight), .foregroundColor: color])
        .draw(at: NSPoint(x: x, y: y))
}

let margin: CGFloat = 40
let bench = NSRect(x: margin, y: 80, width: w - 2 * margin, height: 248)

func draw() {
    bg.setFill()
    NSRect(x: 0, y: 0, width: w, height: h).fill()

    text("Arraste o Flask para a pasta Applications", x: margin, y: 30, size: 20, weight: 600, color: heading)

    // The bench: one recessed panel holding both icons, ruled like a cutting mat. Finder writes the
    // icon names itself, always black over a background picture (even in dark mode), and only pure
    // black hides them: the bench is black, unruled under those names, and the white names are drawn
    // here, below them.
    let panel = NSBezierPath(roundedRect: bench, xRadius: 6, yRadius: 6)
    NSColor.black.setFill()
    panel.fill()
    NSGraphicsContext.saveGraphicsState()
    panel.addClip()
    bg.setFill()
    for x in stride(from: bench.minX + 16, to: bench.maxX, by: 16) { NSRect(x: x, y: bench.minY, width: 1, height: bench.height).fill() }
    for y in stride(from: bench.minY + 16, to: bench.maxY, by: 16) { NSRect(x: bench.minX, y: y, width: bench.width, height: 1).fill() }
    NSGraphicsContext.restoreGraphicsState()
    border.setStroke()
    let edge = NSBezierPath(roundedRect: bench.insetBy(dx: 0.5, dy: 0.5), xRadius: 5.5, yRadius: 5.5)
    edge.lineWidth = 1
    edge.stroke()

    let box = iconY + icon / 2
    for (name, x) in [("Flask", flaskX), ("Applications", appsX)] {
        // One unruled slot holds Finder's hidden name (10 pt, right under the box) and the white one.
        let label = NSAttributedString(string: name, attributes: [.font: font(13, weight: 500), .foregroundColor: ink])
        let slot = label.size().width + 24
        NSColor.black.setFill()
        NSRect(x: x - slot / 2, y: box, width: slot, height: 40).fill()
        label.draw(at: NSPoint(x: x - label.size().width / 2, y: box + 18))
    }

    // Amber is the person's move (ADR-0012): the one drag this window asks for. The app icon's
    // squircle is inset in its box and the folder fills its own, so the gaps differ to look equal.
    let from = flaskX + icon / 2 + 20, to = appsX - icon / 2 - 28
    let arrow = NSBezierPath()
    arrow.move(to: NSPoint(x: from, y: iconY))
    arrow.line(to: NSPoint(x: to, y: iconY))
    arrow.move(to: NSPoint(x: to - 9, y: iconY - 8))
    arrow.line(to: NSPoint(x: to, y: iconY))
    arrow.line(to: NSPoint(x: to - 9, y: iconY + 8))
    arrow.lineWidth = 2
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    accent.setStroke()
    arrow.stroke()

    text("Abra o Flask pela pasta Applications. Aberto direto daqui, ele não consegue se atualizar.",
         x: margin, y: bench.maxY + 20, size: 13, weight: 400, color: muted)
}

func png(scale: CGFloat, to path: String) {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    guard let ctx = CGContext(data: nil, width: Int(w * scale), height: Int(h * scale), bitsPerComponent: 8, bytesPerRow: 0,
                              space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { die("contexto falhou") }
    ctx.translateBy(x: 0, y: h * scale)
    ctx.scaleBy(x: scale, y: -scale)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
    draw()
    guard let data = NSBitmapImageRep(cgImage: ctx.makeImage()!).representation(using: .png, properties: [:]),
          (try? data.write(to: URL(fileURLWithPath: path))) != nil else { die("não gravou \(path)") }
}

png(scale: 1, to: out + ".png")
png(scale: 2, to: out + "@2x.png")
