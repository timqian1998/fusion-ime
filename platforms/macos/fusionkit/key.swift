import CFusionIME

public struct KeyModifiers: OptionSet, Equatable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }

    public static let shift = Self(rawValue: 1 << 0)
    public static let control = Self(rawValue: 1 << 1)
    public static let option = Self(rawValue: 1 << 2)
    public static let command = Self(rawValue: 1 << 3)
    public static let repeating = Self(rawValue: UInt32(fusion_swift_mod_repeat))
}

public struct Key: Equatable {
    public enum Kind: UInt32 {
        case character = 0, backspace, escape, enter, tab, left, right, up, down, pageUp, pageDown
    }

    public let kind: Kind
    public let scalar: Unicode.Scalar?
    public let modifiers: KeyModifiers

    public init(_ kind: Kind, modifiers: KeyModifiers = []) {
        self.kind = kind
        self.scalar = nil
        self.modifiers = modifiers
    }

    public init(character: Unicode.Scalar, modifiers: KeyModifiers = []) {
        self.kind = .character
        self.scalar = character
        self.modifiers = modifiers
    }

    // AppKit maps these keys to control characters or the Unicode private-use function-key range.
    // Keypad Enter can arrive as either U+0003 or U+000D.
    public init?(characters: String?, ignoringModifiers: String?, modifiers: KeyModifiers = []) {
        let input = modifiers.contains(.control) ? ignoringModifiers : characters
        guard let scalars = input?.unicodeScalars, scalars.count == 1, let scalar = scalars.first else {
            return nil
        }
        switch scalar.value {
        case 0x08, 0x7f: self.init(.backspace, modifiers: modifiers)
        case 0x1b: self.init(.escape, modifiers: modifiers)
        case 0x03, 0x0a, 0x0d: self.init(.enter, modifiers: modifiers)
        case 0x09, 0x19: self.init(.tab, modifiers: modifiers)
        case 0xf702: self.init(.left, modifiers: modifiers)
        case 0xf703: self.init(.right, modifiers: modifiers)
        case 0xf700: self.init(.up, modifiers: modifiers)
        case 0xf701: self.init(.down, modifiers: modifiers)
        case 0xf72c: self.init(.pageUp, modifiers: modifiers)
        case 0xf72d: self.init(.pageDown, modifiers: modifiers)
        case 0x20...0x7e: self.init(character: scalar, modifiers: modifiers)
        default: return nil
        }
    }

    public var isLetter: Bool {
        guard let value = scalar?.value else { return false }
        return (65...90).contains(value) || (97...122).contains(value)
    }

    public var deleteLearningSlot: Int? {
        guard modifiers.subtracting(.repeating) == [.control, .shift],
              let value = scalar?.value, (49...57).contains(value) else { return nil }
        return Int(value - 49)
    }

    public var isPunctuation: Bool {
        guard modifiers.intersection([.control, .option, .command]).isEmpty,
              let value = scalar?.value else { return false }
        return (33...47).contains(value) || (58...64).contains(value)
            || (91...96).contains(value) || (123...126).contains(value)
    }

    var abi: fusion_ime_key_event {
        fusion_ime_key_event(kind: kind.rawValue, character: scalar?.value ?? 0, modifiers: modifiers.rawValue)
    }
}
