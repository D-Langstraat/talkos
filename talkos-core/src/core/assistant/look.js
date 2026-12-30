// ============================================================================
// File: talkos-core/src/core/assistant/look.js
// Module: Text of a Window (GJS helper)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Prints the text of one window, the way a screen reader for blind people
// would get it. It changes nothing, takes no picture, and leaves out password
// fields and anything that isn't showing.
//
//   - Input: the title of the window. Output: its text, 12000 letters at most.
//   - Way: every app tells the accessibility service (AT-SPI) what is in its
//     windows, as a tree of parts. This walks through that tree.
//   - It gives up after about four seconds, because someone waits for it.
//   - Limit: an app that tells nothing gives no text.
// ============================================================================

imports.gi.versions.Atspi = '2.0';
const {Atspi, GLib} = imports.gi;

const [title] = ARGV;
const MOST = 12000;
// Microseconds, so this is four seconds from now.
const ENDS = GLib.get_monotonic_time() + 4000000;
const {Role, StateType} = Atspi;
const lines = [];
let size = 0;

// Adds one piece of text to the lines. Empty ones and a repeat of the last one
// are left out, and so is the sign that stands for a picture in a text.
function add(text) {
    text = text.replace(/\ufffc/g, '').trim();
    if (!text || lines[lines.length - 1] === text)
        return;
    lines.push(text);
    size += text.length;
}

// Reads one part of the window and then everything in it. `depth` is how deep
// in the tree it is, with a limit against trees without an end.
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

// Returns the window with the title that was asked for, or null. Of several
// with that title it is the one that is in use, or else the first.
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

// END OF FILE
