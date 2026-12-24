import AppKit

/// What a pasteboard holds that the bar takes as items. Reading it is only done on a drop or a ⌘V.
@MainActor
enum Pasteboards {
    static let fileOptions: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]

    static func files(in pasteboard: NSPasteboard) -> [URL] {
        pasteboard.readObjects(forClasses: [NSURL.self], options: fileOptions) as? [URL] ?? []
    }

    static func promises(in pasteboard: NSPasteboard) -> [NSFilePromiseReceiver] {
        pasteboard.readObjects(forClasses: [NSFilePromiseReceiver.self]) as? [NSFilePromiseReceiver] ?? []
    }

    /// A picture when no text is on the pasteboard, or an image type comes before it. Office and iWork put an
    /// image beside the text they copy, after it.
    static func holdsPicture(_ types: [NSPasteboard.PasteboardType]) -> Bool {
        let images = Set(NSImage.imageTypes).union([NSPasteboard.PasteboardType.png.rawValue])
        guard let first = types.firstIndex(where: { images.contains($0.rawValue) }) else { return false }
        guard let text = types.firstIndex(of: .string) else { return true }
        return first < text
    }

    /// The picture's bytes and file extension: a photo's own JPEG or HEIC as it is, anything else as PNG.
    static func picture(in pasteboard: NSPasteboard) -> (Data, String)? {
        guard holdsPicture(pasteboard.types ?? []) else { return nil }
        for (type, ext) in [("public.jpeg", "jpg"), ("public.heic", "heic"), ("public.png", "png")] {
            if let data = pasteboard.data(forType: NSPasteboard.PasteboardType(type)) { return (data, ext) }
        }
        guard let image = NSImage(pasteboard: pasteboard), let tiff = image.tiffRepresentation,
            let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
        else { return nil }
        return (png, "png")
    }

    /// Whether a drag carries something to add; text alone is left to the text view.
    static func canTake(_ pasteboard: NSPasteboard) -> Bool {
        pasteboard.canReadObject(forClasses: [NSURL.self], options: fileOptions)
            || pasteboard.canReadObject(forClasses: [NSFilePromiseReceiver.self])
            || holdsPicture(pasteboard.types ?? [])
    }

    /// The types a view must register to be offered such a drag.
    static var dragTypes: [NSPasteboard.PasteboardType] {
        [.fileURL, .png, .tiff]
            + NSFilePromiseReceiver.readableDraggedTypes.map { NSPasteboard.PasteboardType($0) }
            + NSImage.imageTypes.map { NSPasteboard.PasteboardType($0) }
    }

    /// What was copied, from its types alone: "file", "picture" or none.
    static func offer(from pasteboard: NSPasteboard) -> String? {
        let types = pasteboard.types ?? []
        if types.contains(.fileURL) { return "file" }
        return holdsPicture(types) ? "picture" : nil
    }
}

/// The bar's background, which takes drops that miss the text view.
final class BarBackground: NSVisualEffectView {
    var onDrop: ((NSPasteboard) -> Bool)?

    override init(frame: NSRect) {
        super.init(frame: frame)
        registerForDraggedTypes(Pasteboards.dragTypes)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        Pasteboards.canTake(sender.draggingPasteboard) ? .copy : []
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        onDrop?(sender.draggingPasteboard) ?? false
    }
}
