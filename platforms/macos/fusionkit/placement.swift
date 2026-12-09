import CoreGraphics

/// Candidate window width within one composition (M17, same rule as Windows T54).
/// The window widens at once when the candidates need more room, shrinks only
/// when they need clearly less, and otherwise keeps its width so that ordinary
/// typing does not make it jump.
public enum CandidateWidth {
    /// Shrink once the needed width drops below this share of the current one.
    public static let shrinkRatio: CGFloat = 0.75

    /// `current` is 0 when nothing has been shown yet in this composition.
    public static func resolve(needed: CGFloat, current: CGFloat) -> CGFloat {
        guard current > 0, needed < current else { return needed }
        return needed < current * shrinkRatio ? needed : current
    }
}

/// Maintains a composition's initial anchor within one screen's visible frame.
/// The layout decides the width (see `CandidateWidth`); the left edge stays put
/// unless the window would run past the right side of the screen.
public struct CandidatePlacement {
    private var screen: CGRect?
    private var anchor: CGRect = .zero
    private var left: CGFloat = 0
    private var width: CGFloat = 0
    private var above = false

    public init() {}

    public func retainedWidth(on visible: CGRect) -> CGFloat {
        screen == visible ? width : 0
    }

    public mutating func frame(caret: CGRect, screen visible: CGRect, requested: CGSize) -> CGRect {
        if screen != visible {
            screen = visible
            anchor = caret
            left = caret.minX
            width = 0
            above = false
        }

        let gap: CGFloat = 5
        width = min(visible.width, requested.width)
        let height = min(visible.height, requested.height)
        left = max(visible.minX, min(left, visible.maxX - width))
        let below = anchor.minY - gap - height
        let upper = anchor.maxY + gap
        if !above && below < visible.minY {
            above = upper + height <= visible.maxY || visible.maxY - anchor.maxY > anchor.minY - visible.minY
        }
        let bottom = max(visible.minY, min(visible.maxY - height, above ? upper : below))
        return CGRect(x: left, y: bottom, width: width, height: height)
    }
}
