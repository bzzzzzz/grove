import Carbon

/// A system-wide key press, through Carbon, which needs no permission.
@MainActor
final class HotKey {
    private let action: @MainActor () -> Void
    private var ref: EventHotKeyRef?
    private var handlerInstalled = false

    init(action: @escaping @MainActor () -> Void) {
        self.action = action
    }

    /// Takes these keys in place of those held now. False when another app holds the keys for itself alone, and
    /// then none are held: the caller registers the old ones again. One that doesn't, or a shortcut of macOS's, isn't
    /// seen.
    func register(keyCode: Int, modifiers: Int) -> Bool {
        unregister()
        guard installHandler() else { return false }
        let id = EventHotKeyID(signature: 0x7468_6779, id: 1)
        return RegisterEventHotKey(
            UInt32(keyCode), UInt32(modifiers), id, GetApplicationEventTarget(), UInt32(kEventHotKeyExclusive), &ref) == noErr
    }

    func unregister() {
        if let ref { UnregisterEventHotKey(ref) }
        ref = nil
    }

    private func installHandler() -> Bool {
        if handlerInstalled { return true }
        var kind = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let me = Unmanaged.passUnretained(self).toOpaque()
        let installed = InstallEventHandler(
            GetApplicationEventTarget(),
            { _, _, data in
                // Carbon calls this on the main thread.
                let hotKey = Unmanaged<HotKey>.fromOpaque(data!).takeUnretainedValue()
                MainActor.assumeIsolated { hotKey.action() }
                return noErr
            }, 1, &kind, me, nil)
        handlerInstalled = installed == noErr
        return handlerInstalled
    }
}
