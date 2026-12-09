import CoreGraphics

public struct KeyboardViewport: Equatable {
    public let size: CGSize
    public let scale: CGFloat

    public init?(size: CGSize, hostWidth: CGFloat, targetHeight: CGFloat, scale: CGFloat) {
        guard size.width.isFinite, size.height.isFinite, scale.isFinite,
              size.width > 0, size.height > KeyboardLayout.barHeight, scale >= 1,
              abs(size.width - hostWidth) <= 0.5, abs(size.height - targetHeight) <= 0.5
        else { return nil }
        self.size = size
        self.scale = scale
    }
}

public struct KeyboardViewportGate {
    private var previousFrame: KeyboardViewport?

    public init() {}

    public mutating func layoutChanged(to viewport: KeyboardViewport?) {
        if viewport != previousFrame { previousFrame = nil }
    }

    // The host can change a width that already matches the root view in a subsequent frame.
    // Waiting through a display interval also separates removal of the old layers from allocation.
    public mutating func confirmFrame(_ viewport: KeyboardViewport) -> Bool {
        defer { previousFrame = viewport }
        return viewport == previousFrame
    }
}
