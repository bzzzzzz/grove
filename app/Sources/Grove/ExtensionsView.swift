import AppKit
import GroveCore

/// The part of Settings with the extensions: what each is, how it stands, and its switches.
@MainActor
final class ExtensionsView: NSStackView {
    private let extensions: Extensions
    private let core: Core
    private let terminal: Terminal
    private let rows = NSStackView()
    private let scroll = NSScrollView()
    private var height: NSLayoutConstraint!
    private var shown: Shown?
    private let width: CGFloat = 460

    /// What was drawn last, so that a refresh that changes nothing doesn't take a switch from under the pointer.
    private struct Shown: Equatable {
        var list: [Extension]
        var problem: String?
        var isServiceRunning: Bool?
        var isChanging: Bool
        var refusals: [String: String]
        var graphs: [Graph]
    }

    init(extensions: Extensions, core: Core, terminal: Terminal) {
        self.extensions = extensions
        self.core = core
        self.terminal = terminal
        super.init(frame: .zero)
        rows.orientation = .vertical
        rows.alignment = .leading
        rows.spacing = 18
        rows.edgeInsets = NSEdgeInsets(top: 4, left: 0, bottom: 4, right: 0)
        rows.translatesAutoresizingMaskIntoConstraints = false
        scroll.contentView = TopClipView()
        scroll.documentView = rows
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        orientation = .vertical
        alignment = .leading
        addArrangedSubview(label("Extensions", bold: true))
        addArrangedSubview(scroll)
        height = scroll.heightAnchor.constraint(equalToConstant: 40)
        NSLayoutConstraint.activate([
            height, scroll.widthAnchor.constraint(equalToConstant: width + 20),
            rows.widthAnchor.constraint(equalToConstant: width),
        ])
        update()
    }

    required init(coder: NSCoder) { fatalError("not from a nib") }

    /// Draws how the extensions stand now; false when nothing changed.
    @discardableResult
    func update() -> Bool {
        let now = Shown(
            list: extensions.list, problem: extensions.problem, isServiceRunning: extensions.isServiceRunning,
            isChanging: extensions.isChanging, refusals: extensions.refusals,
            graphs: core.graphs.filter { $0.usable && $0.server == nil })
        guard now != shown else { return false }
        shown = now
        var views: [NSView] = []
        if let problem = now.problem { views.append(label(problem, color: .systemRed)) }
        if now.isServiceRunning == false {
            views.append(label("The service isn't running, so no extension runs: run grove serve on.", color: .systemOrange))
        }
        views += now.list.map { block($0, now) }
        if views.isEmpty { views = [label("Reading…", color: .secondaryLabelColor)] }
        rows.setViews(views, in: .top)
        rows.layoutSubtreeIfNeeded()
        height.constant = min(rows.fittingSize.height, 440)
        return true
    }

    private func block(_ one: Extension, _ now: Shown) -> NSView {
        let name = one.name
        var views: [NSView] = []
        let title = label(one.title, bold: true)
        // One elsewhere is turned on where it is.
        if one.graphs == nil, one.server == nil {
            let isOn = Switch(isOn: one.isOn, isEnabled: !now.isChanging, says: one.title) { [extensions] on in
                Task { await extensions.turn(name, on: on) }
            }
            views.append(row([title, isOn]))
        } else {
            views.append(title)
        }
        if !one.about.isEmpty { views.append(label(one.about, color: .secondaryLabelColor)) }
        let isWrong = one.state == .failing || one.state == .unusable
        views.append(label(one.stateText(), color: isWrong ? .systemRed : .labelColor))
        if one.state == .needsSetup, let arguments = extensions.setupArguments(name, graphs: now.graphs) {
            views.append(Button("Set up…") { [terminal] in terminal.run(arguments) })
        }
        if let own = one.graphs {
            for graph in now.graphs {
                let listed = own.first { $0.root == graph.root }
                let isOn = Switch(isOn: listed != nil, isEnabled: !now.isChanging, says: "\(one.title) for \(graph.name)") {
                    [extensions] on in
                    Task { await extensions.turn(name, on: on, root: graph.root) }
                }
                views.append(row([label(graph.name), isOn]))
                if let problem = listed?.problem {
                    views.append(label("\(graph.name): \(problem)", color: .systemRed))
                }
            }
        }
        let notices = Switch(isOn: !one.isMuted, isEnabled: !now.isChanging, says: "Notifications of \(one.title)") {
            [extensions] on in
            Task { await extensions.mute(name, on: !on) }
        }
        views.append(row([label("Notifications"), notices]))
        if let refusal = now.refusals[name] { views.append(label(refusal, color: .systemRed)) }
        let block = NSStackView(views: views)
        block.orientation = .vertical
        block.alignment = .leading
        block.spacing = 5
        return block
    }

    /// The first at the left, the second at the right.
    private func row(_ views: [NSView]) -> NSView {
        let row = NSStackView()
        row.addView(views[0], in: .leading)
        row.addView(views[1], in: .trailing)
        row.widthAnchor.constraint(equalToConstant: width).isActive = true
        return row
    }

    private func label(_ text: String, color: NSColor = .labelColor, bold: Bool = false) -> NSTextField {
        let field = NSTextField(wrappingLabelWithString: text)
        if bold { field.font = .boldSystemFont(ofSize: 13) }
        field.textColor = color
        field.preferredMaxLayoutWidth = width - 60
        return field
    }
}

/// Keeps the document at the top.
private final class TopClipView: NSClipView {
    override var isFlipped: Bool { true }
}

private final class Switch: NSSwitch {
    private let onTurn: (Bool) -> Void

    init(isOn: Bool, isEnabled: Bool, says: String, onTurn: @escaping (Bool) -> Void) {
        self.onTurn = onTurn
        super.init(frame: .zero)
        controlSize = .mini
        state = isOn ? .on : .off
        self.isEnabled = isEnabled
        setAccessibilityLabel(says)
        target = self
        action = #selector(turn)
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    @objc private func turn() { onTurn(state == .on) }
}

private final class Button: NSButton {
    private let onPress: () -> Void

    init(_ title: String, onPress: @escaping () -> Void) {
        self.onPress = onPress
        super.init(frame: .zero)
        self.title = title
        bezelStyle = .rounded
        target = self
        action = #selector(press)
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    @objc private func press() { onPress() }
}
