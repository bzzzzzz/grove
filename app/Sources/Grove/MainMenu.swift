import AppKit

/// The app's menu bar, seen only while a page's window is open. Its keys work in every window: text views get ⌘V, ⌘C,
/// ⌘X, ⌘A and ⌘Z only through it.
@MainActor
func mainMenu() -> NSMenu {
    let shift: NSEvent.ModifierFlags = [.command, .shift]
    let main = NSMenu()
    func add(_ title: String, _ items: [(String, Selector, String, NSEvent.ModifierFlags)?]) {
        let menu = NSMenu(title: title)
        for item in items {
            guard let (title, action, key, flags) = item else {
                menu.addItem(.separator())
                continue
            }
            menu.addItem(withTitle: title, action: action, keyEquivalent: key).keyEquivalentModifierMask = flags
        }
        let item = NSMenuItem()
        item.submenu = menu
        main.addItem(item)
    }
    add(
        "Grove",
        [
            ("Hide Grove", #selector(NSApplication.hide(_:)), "h", .command), nil,
            // Without a key: ⌘Q, pressed to be done with a page, would stop the capture too.
            ("Quit Grove", #selector(NSApplication.terminate(_:)), "", []),
        ])
    add(
        "File",
        [
            ("Open in Browser", #selector(PageWindow.openInBrowser), "", []), nil,
            ("Close Window", #selector(NSWindow.performClose(_:)), "w", .command),
        ])
    add(
        "Edit",
        [
            ("Undo", Selector(("undo:")), "z", .command), ("Redo", Selector(("redo:")), "z", shift), nil,
            ("Cut", #selector(NSText.cut(_:)), "x", .command), ("Copy", #selector(NSText.copy(_:)), "c", .command),
            ("Paste", #selector(NSText.paste(_:)), "v", .command),
            ("Select All", #selector(NSText.selectAll(_:)), "a", .command), nil,
            ("Find…", #selector(PageWindow.findInPage), "f", .command),
            ("Find Next", #selector(PageWindow.findNextInPage), "g", .command),
            ("Find Previous", #selector(PageWindow.findPreviousInPage), "g", shift),
        ])
    add(
        "View",
        [
            ("Reload", #selector(PageWindow.reloadPage), "r", .command),
            ("Back", #selector(PageWindow.pageBack), "[", .command),
            ("Forward", #selector(PageWindow.pageForward), "]", .command),
        ])
    return main
}
