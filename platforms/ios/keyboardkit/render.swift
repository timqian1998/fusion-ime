import CoreGraphics
import CoreText
import Foundation
import FusionKit

#if os(iOS)
import UIKit
#elseif os(macOS)
import AppKit
#endif

public struct KeyboardTheme {
    let dark: Bool
    let key: CGColor
    let edge: CGColor
    let shadow: CGColor
    let pressed: CGColor
    let text: CGColor
    let note: CGColor
    let accent: CGColor
    let accentText: CGColor
    let candidateSelection: CGColor
    let warning: CGColor

    public init(dark: Bool) {
        self.dark = dark
        func rgb(_ hex: UInt32, alpha: CGFloat = 1) -> CGColor {
            CGColor(srgbRed: CGFloat((hex >> 16) & 255) / 255, green: CGFloat((hex >> 8) & 255) / 255,
                    blue: CGFloat(hex & 255) / 255, alpha: alpha)
        }
        key = rgb(dark ? 0x3b3b3d : 0xffffff)
        edge = rgb(dark ? 0xffffff : 0x1f1e24, alpha: dark ? 0.19 : 0.24)
        shadow = rgb(0x08080d, alpha: dark ? 0.30 : 0.14)
        pressed = rgb(dark ? 0x55515d : 0xe8e4f4)
        text = rgb(dark ? 0xfaf9fc : 0x17161b)
        note = rgb(dark ? 0xc1bec6 : 0x66636d)
        accent = rgb(dark ? 0x423968 : 0xeae4fc)
        accentText = rgb(dark ? 0xf2eaff : 0x33245e)
        candidateSelection = rgb(dark ? 0x363639 : 0xf7f8fa)
        warning = rgb(dark ? 0xf8c483 : 0x7c4304)
    }
}

enum Artwork {
    case fill(CGRect, CGColor, radius: CGFloat)
    case shape(CGPath, CGColor)
    case ink(CGRect, (CGContext) -> Void)

    func draw(in context: CGContext) {
        switch self {
        case let .fill(rect, color, radius):
            guard !rect.isEmpty else { return }
            context.setFillColor(color)
            if radius == 0 {
                context.fill(rect)
            } else {
                context.addPath(CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil))
                context.fillPath()
            }
        case let .shape(path, color):
            context.setFillColor(color)
            context.addPath(path)
            context.fillPath()
        case let .ink(_, draw):
            draw(context)
        }
    }
}

struct ScrollArtwork {
    let frame: CGRect
    let elements: () -> [Artwork]
}

struct KeyboardDrawing {
    let theme: KeyboardTheme

    func key(_ frame: KeyFrame, shift: ShiftState, pressed: Bool = false) -> [Artwork] {
        let label: Artwork?
        switch frame.key {
        case .globe:
            label = symbol("globe", in: frame.cap, size: 18)
        case .symbol:
            label = punctuationLabel(frame, in: frame.cap, size: 24)
        case .letter, .digit, .comma:
            label = centered(frame.label, in: frame.cap, size: 24, color: theme.text)
        case .shift:
            let name: String
            switch shift {
            case .lower: name = "shift"
            case .once: name = "shift.fill"
            case .locked: name = "capslock.fill"
            }
            label = symbol(name, in: frame.cap, size: 18)
        case .backspace:
            label = symbol("delete.left", in: frame.cap, size: 18)
        case .enter where frame.label.isEmpty:
            label = symbol("return", in: frame.cap, size: 18)
        case .space:
            let badge = TextLayout(frame.label, size: 11, color: theme.note)
            label = text(badge, at: CGPoint(x: frame.cap.maxX - badge.width - 6,
                                            y: frame.cap.maxY - badge.height - 3))
        default:
            label = centered(frame.label, in: frame.cap, size: 16, color: theme.text)
        }
        return cap(frame.cap, surface: pressed ? theme.pressed : theme.key) + [label].compactMap { $0 }
    }

    func bar(_ layout: BarLayout, expanded: Bool, warning: String?, hairline: CGFloat) -> [Artwork] {
        if let button = layout.expand {
            let name = expanded ? "chevron.up" : "chevron.down"
            let divider = CGRect(x: button.rect.minX, y: 8, width: hairline, height: button.rect.height - 16)
            return [.fill(divider, theme.edge, radius: 0)] + [symbol(name, in: button.rect, size: 15)].compactMap { $0 }
        }
        // Keep essential loading and error feedback available when there is no candidate content.
        guard let warning else { return [] }
        return [centered(warning, in: layout.content, size: 11, color: theme.warning)].compactMap { $0 }
    }

    func filters(_ layout: CandidatePanelLayout, hairline: CGFloat) -> [Artwork] {
        guard let first = layout.filters.first, let last = layout.filters.last else { return [] }
        let rail = first.rect.union(last.rect).insetBy(dx: 3, dy: 1)
        var result: [Artwork] = [.fill(rail, theme.key, radius: 10)]
        for button in layout.filters {
            let active = button.action == .filter(layout.selected)
            let rect = button.rect.insetBy(dx: 4, dy: 2)
            if active { result.append(.fill(rect, theme.accent, radius: 7)) }
            let color = active ? theme.accentText : (button.enabled ? theme.text : theme.note)
            if let label = centered(button.title, in: rect, size: 13, color: color) { result.append(label) }
            if button.rect != last.rect {
                result.append(.fill(CGRect(x: rect.minX + 4, y: button.rect.maxY,
                                           width: rect.width - 8, height: hairline), theme.edge, radius: 0))
            }
        }
        return result
    }

    func candidates(_ layout: CandidateLayout, hairline: CGFloat) -> [ScrollArtwork] {
        if layout.grid {
            return layout.rows.map { row in
                let y = layout.cells[row.lowerBound].frame.minY
                let frame = CGRect(x: 0, y: y, width: layout.size.width,
                                   height: layout.cells[row.lowerBound].frame.height)
                return ScrollArtwork(frame: frame) {
                    [.fill(CGRect(x: 0, y: y, width: frame.width, height: hairline), theme.edge, radius: 0)]
                        + row.flatMap { candidate(layout.cells[$0], highlighted: false) }
                }
            }
        }
        return layout.cells.map { cell in
            ScrollArtwork(frame: cell.frame) {
                candidate(cell, highlighted: layout.highlightFirst && cell.index == 0)
            }
        }
    }

    private func candidate(_ cell: CandidateCell, highlighted: Bool) -> [Artwork] {
        var elements: [Artwork] = []
        if highlighted {
            elements.append(.fill(cell.frame.insetBy(dx: 0, dy: 2), theme.candidateSelection, radius: 9))
        }
        if let label = text(cell.text, at: cell.textOrigin) { elements.append(label) }
        if let point = cell.noteOrigin, let note = text(cell.note, at: point) { elements.append(note) }
        return elements
    }

    func bubble(_ key: KeyFrame, layout: KeyboardLayout, shift: ShiftState) -> [Artwork] {
        guard key.showsBubble else { return self.key(key, shift: shift, pressed: true) }
        let top = layout.bubble(for: key)
        let cap = key.cap
        let path = CGMutablePath()
        let shoulder = top.maxY - 7
        let join = cap.minY + 10
        path.move(to: CGPoint(x: top.minX + 10, y: top.minY))
        path.addLine(to: CGPoint(x: top.maxX - 10, y: top.minY))
        path.addQuadCurve(to: CGPoint(x: top.maxX, y: top.minY + 10),
                          control: CGPoint(x: top.maxX, y: top.minY))
        path.addLine(to: CGPoint(x: top.maxX, y: shoulder))
        path.addCurve(to: CGPoint(x: cap.maxX, y: join),
                      control1: CGPoint(x: top.maxX, y: join - 7), control2: CGPoint(x: cap.maxX, y: join - 9))
        path.addLine(to: CGPoint(x: cap.maxX, y: cap.maxY - 7))
        path.addQuadCurve(to: CGPoint(x: cap.maxX - 7, y: cap.maxY),
                          control: CGPoint(x: cap.maxX, y: cap.maxY))
        path.addLine(to: CGPoint(x: cap.minX + 7, y: cap.maxY))
        path.addQuadCurve(to: CGPoint(x: cap.minX, y: cap.maxY - 7),
                          control: CGPoint(x: cap.minX, y: cap.maxY))
        path.addLine(to: CGPoint(x: cap.minX, y: join))
        path.addCurve(to: CGPoint(x: top.minX, y: shoulder),
                      control1: CGPoint(x: cap.minX, y: join - 9), control2: CGPoint(x: top.minX, y: join - 7))
        path.addLine(to: CGPoint(x: top.minX, y: top.minY + 10))
        path.addQuadCurve(to: CGPoint(x: top.minX + 10, y: top.minY),
                          control: CGPoint(x: top.minX, y: top.minY))
        path.closeSubpath()
        var shadow = CGAffineTransform(translationX: 0, y: 0.8)
        let label: Artwork?
        if case .symbol = key.key { label = punctuationLabel(key, in: top, size: 31) }
        else { label = centered(key.label, in: top, size: 31, color: theme.text) }
        return [.shape(path.copy(using: &shadow) ?? path, theme.shadow), .shape(path, theme.key)]
            + [label].compactMap { $0 }
    }

    func punctuation(_ keys: [KeyFrame], selected: KeyboardKey?) -> [Artwork] {
        guard let first = keys.first, let last = keys.last else { return [] }
        var elements = cap(first.hit.union(last.hit).insetBy(dx: -2, dy: -2), surface: theme.key)
        for key in keys {
            if key.key == selected { elements.append(.fill(key.cap, theme.accent, radius: 6)) }
            if let label = centered(key.label, in: key.cap, size: 23, color: theme.text) { elements.append(label) }
        }
        return elements
    }

    private func cap(_ rect: CGRect, surface: CGColor) -> [Artwork] {
        // The existing hard shadow is a second rounded fill, so neither layer needs a backing image.
        [.fill(rect.offsetBy(dx: 0, dy: 0.8), theme.shadow, radius: 7), .fill(rect, surface, radius: 7)]
    }

    private func text(_ layout: TextLayout, at point: CGPoint, centeredIn width: CGFloat? = nil) -> Artwork? {
        let bounds = layout.inkBounds(at: point, centeredIn: width)
        guard !bounds.isNull else { return nil }
        return .ink(bounds, { layout.draw(in: $0, at: point, centeredIn: width) })
    }

    private func centered(_ value: String, in rect: CGRect, size: CGFloat, color: CGColor) -> Artwork? {
        let layout = TextLayout(value, size: size, color: color)
        return text(layout, at: CGPoint(x: rect.minX, y: rect.midY - layout.height / 2), centeredIn: rect.width)
    }

    private func punctuationLabel(_ key: KeyFrame, in rect: CGRect, size: CGFloat) -> Artwork? {
        guard case .symbol(let scalar) = key.key else { return nil }
        let literal = String(scalar)
        let value = TextLayout.canDraw(key.label, japanese: false, checkBMP: true) ? key.label : literal
        guard TextLayout.canDraw(value, japanese: false, checkBMP: true) else { return nil }
        var fontSize = size
        var layout = TextLayout(value, size: fontSize, color: theme.text)
        var ink = layout.inkBounds(at: .zero, centeredIn: nil)
        guard !ink.isNull else { return nil }
        let width = max(1, rect.width - 4)
        while ink.width > width && fontSize > 6 {
            fontSize = max(6, min(fontSize - 1, floor(fontSize * width / ink.width)))
            layout = TextLayout(value, size: fontSize, color: theme.text)
            ink = layout.inkBounds(at: .zero, centeredIn: nil)
        }
        return text(layout, at: CGPoint(x: rect.midX - ink.midX, y: rect.midY - layout.height / 2))
    }

    private func symbol(_ name: String, in rect: CGRect, size: CGFloat) -> Artwork? {
        #if os(iOS)
        let configuration = UIImage.SymbolConfiguration(pointSize: size, weight: .regular)
        guard let image = UIImage(systemName: name, withConfiguration: configuration)?
            .withTintColor(UIColor(cgColor: theme.text), renderingMode: .alwaysOriginal) else { return nil }
        #elseif os(macOS)
        let configuration = NSImage.SymbolConfiguration(pointSize: size, weight: .regular)
            .applying(.init(paletteColors: [NSColor(cgColor: theme.text) ?? .labelColor]))
        guard let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
            .withSymbolConfiguration(configuration) else { return nil }
        #endif
        let bounds = CGRect(x: rect.midX - image.size.width / 2, y: rect.midY - image.size.height / 2,
                            width: image.size.width, height: image.size.height)
        return .ink(bounds.insetBy(dx: -1, dy: -1)) { context in
            #if os(iOS)
            UIGraphicsPushContext(context)
            image.draw(in: bounds)
            UIGraphicsPopContext()
            #elseif os(macOS)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
            image.draw(in: bounds, from: .zero, operation: .sourceOver, fraction: 1,
                       respectFlipped: true, hints: nil)
            NSGraphicsContext.restoreGraphicsState()
            #endif
        }
    }
}
