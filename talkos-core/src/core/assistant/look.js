// Prints the text of one window, the way a screen reader for blind people
// would get it. It changes nothing, takes no picture, and leaves out password
// fields and anything that isn't showing.
imports.gi.versions.Atspi = '2.0';
const {Atspi, GLib} = imports.gi;

const [title] = ARGV;
const MOST = 12000;
const ENDS = GLib.get_monotonic_time() + 4000000;
const {Role, StateType} = Atspi;
const lines = [];
let size = 0;

function add(text) {
    text = text.replace(/\ufffc/g, '').trim();
    if (!text || lines[lines.length - 1] === text)
        return;
    lines.push(text);
    size += text.length;
}

function read(node, depth) {
    if (!node || depth > 60 || size > MOST || GLib.get_monotonic_time() > ENDS)
        return;
    try {
        const role = node.get_role();
        if (role === Role.PASSWORD_TEXT)
            return;
        const states = node.get_state_set();
        if (depth > 0 && !states.contains(StateType.SHOWING))
            return;
        const text = node.get_text_iface();
        if (text) {
            const length = Atspi.Text.prototype.get_character_count.call(text);
            // A long terminal or document: its end is what is being looked at.
            add(Atspi.Text.prototype.get_text.call(text, Math.max(0, length - 6000), length));
        } else if (depth > 0) {
            add(node.get_name() ?? '');
        }
        const count = Math.min(node.get_child_count(), 400);
        for (let i = 0; i < count; i++)
            read(node.get_child_at_index(i), depth + 1);
    } catch {
        // It closed or changed while being read.
    }
}

function find() {
    const desktop = Atspi.get_desktop(0);
    let near = null;
    for (let i = 0; i < desktop.get_child_count(); i++) {
        const program = desktop.get_child_at_index(i);
        try {
            for (let j = 0; j < program.get_child_count(); j++) {
                const window = program.get_child_at_index(j);
                if (window.get_name() !== title)
                    continue;
                if (window.get_state_set().contains(StateType.ACTIVE))
                    return window;
                near ??= window;
            }
        } catch {
            // A program that doesn't answer.
        }
    }
    return near;
}

Atspi.init();
Atspi.set_timeout(800, 1500);
const window = find();
if (window)
    read(window, 0);
print(lines.join('\n').slice(0, MOST));
