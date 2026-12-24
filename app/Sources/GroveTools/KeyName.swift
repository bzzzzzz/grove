import Carbon

/// How keys are named: the modifiers in the order ⌃⌥⇧⌘, then the key's name by its code, or `fallback` (the
/// event's characters ignoring modifiers) uppercased. `modifiers` are Carbon's.
public func keyName(keyCode: Int, modifiers: Int, fallback: String) -> String {
    var name = ""
    for (flag, symbol) in [(controlKey, "⌃"), (optionKey, "⌥"), (shiftKey, "⇧"), (cmdKey, "⌘")]
    where modifiers & flag != 0 {
        name += symbol
    }
    return name + (keyNames[keyCode] ?? fallback.uppercased())
}

private let keyNames: [Int: String] = [
    kVK_Space: "Space", kVK_Return: "Return", kVK_Tab: "Tab", kVK_Delete: "Delete",
    kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_UpArrow: "↑", kVK_DownArrow: "↓",
    kVK_F1: "F1", kVK_F2: "F2", kVK_F3: "F3", kVK_F4: "F4", kVK_F5: "F5", kVK_F6: "F6",
    kVK_F7: "F7", kVK_F8: "F8", kVK_F9: "F9", kVK_F10: "F10", kVK_F11: "F11", kVK_F12: "F12",
]
