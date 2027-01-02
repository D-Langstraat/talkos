// The text editor of the desktop says that a file changed on the disk, and has
// a button that shows the new one. This presses it, for files of these names,
// and only in a window where nothing was typed that isn't saved.
//
// The editor looks at the disk a few seconds after somebody came back to its
// window, so this waits for that, and ends when the window closes or after a
// while.
imports.gi.versions.Atspi = '2.0';
const {Atspi, GLib} = imports.gi;

const PATIENCE = 15 * 60, EVERY = 700, NOTICES_IN = 25;
const EDITORS = ['gnome-text-editor', 'org.gnome.TextEditor'];
const {Role, StateType} = Atspi;
const begins = GLib.get_monotonic_time();
const loop = new GLib.MainLoop(null, false);
let pressed = 0, gone = 0, until = NOTICES_IN;
let was_there = false;

function seconds() {
    return (GLib.get_monotonic_time() - begins) / 1000000;
}

function button(node, depth, ends) {
    if (!node || depth > 40 || seconds() > ends)
        return null;
    const role = node.get_role();
    if (role === Role.TEXT || !node.get_state_set().contains(StateType.SHOWING) && depth > 0)
        return null;
    if ((role === Role.PUSH_BUTTON || role === Role.BUTTON) &&
        /discard/i.test(node.get_name() ?? '') && /reload/i.test(node.get_name() ?? ''))
        return node;
    const count = Math.min(node.get_child_count(), 200);
    for (let i = 0; i < count; i++) {
        const found = button(node.get_child_at_index(i), depth + 1, ends);
        if (found)
            return found;
    }
    return null;
}

// Windows of the editor that show one of these files, all of it saved.
function* theirs() {
    const desktop = Atspi.get_desktop(0);
    desktop.clear_cache();
    for (let i = 0; i < desktop.get_child_count(); i++) {
        const program = desktop.get_child_at_index(i);
        if (!program || !EDITORS.includes(program.get_name()))
            continue;
        for (let j = 0; j < program.get_child_count(); j++) {
            const window = program.get_child_at_index(j);
            const title = (window?.get_name() ?? '').trim();
            if (window && !/^[*•●]/.test(title) && ARGV.some(name => title.includes(name)))
                yield window;
        }
    }
}

function look() {
    let there = false, in_front = false;
    try {
        for (const window of theirs()) {
            there = true;
            const active = window.get_state_set().contains(StateType.ACTIVE);
            in_front ||= active;
            if (active && !was_there)
                until = seconds() + NOTICES_IN;
            if (seconds() > until)
                continue;
            const found = button(window, 0, seconds() + 6);
            if (found && found.get_action_iface()?.do_action(0))
                pressed++;
        }
        was_there = in_front;
    } catch {
        // It closed, or doesn't answer.
    }
    gone = there ? 0 : gone + 1;
    return pressed === 0 && gone < 4 && seconds() < PATIENCE;
}

Atspi.init();
Atspi.set_timeout(800, 1500);
GLib.timeout_add(GLib.PRIORITY_DEFAULT, EVERY, () => {
    if (look())
        return GLib.SOURCE_CONTINUE;
    loop.quit();
    return GLib.SOURCE_REMOVE;
});
loop.run();
print(pressed);
