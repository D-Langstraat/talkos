// The desktops, each one with a number that stays its own. A new one to the
// left of all others makes no "desktop 2" out of what was desktop 1 a moment
// ago. One that somebody made or gave a name stays when it's empty, and is
// there again at the next sign-in, until they close it.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

const KEPT = 'kept-desktops';
const NAMES = 'workspace-names';
const NOT_A_NAME = /^(Desktop|Workspace) \d+$/;
const MOST = 36;
const A_DAY = 86400;

// For as long as the desktop runs, also when this is switched off and on.
let broughtBack = false;

const manager = () => global.workspace_manager;
const all = () => Array.from({length: manager().get_n_workspaces()},
    (_, i) => manager().get_workspace_by_index(i));

function windowsOn(workspace) {
    return workspace.list_windows()
        .filter(window => !window.is_on_all_workspaces() && !window.is_skip_taskbar());
}

// GNOME takes away what is empty, unless something is about to open there. This
// is that sign, and GNOME may use it for its own moments in between.
function keep(workspace) {
    if (workspace._talkosKept)
        return;
    const wait = () => GLib.timeout_add_seconds(GLib.PRIORITY_LOW, A_DAY, () => true);
    let theirs = workspace._keepAliveId ?? 0;
    let ours = theirs ? 0 : wait();
    Object.defineProperty(workspace, '_keepAliveId', {
        configurable: true,
        get: () => theirs || ours,
        set: id => {
            theirs = id;
            ours = id ? 0 : ours || wait();
        },
    });
    workspace._talkosKept = () => {
        delete workspace._keepAliveId;
        delete workspace._talkosKept;
        if (ours)
            GLib.source_remove(ours);
        if (theirs)
            workspace._keepAliveId = theirs;
    };
}

export class Desktops {
    // `ours` finds our own window.
    constructor(settings, ours) {
        this._settings = settings;
        this._ours = ours;
        this._preferences = new Gio.Settings({schema_id: 'org.gnome.desktop.wm.preferences'});
        this._bringBack();
        const changed = () => this._soon();
        manager().connectObject('notify::n-workspaces', changed,
            'workspaces-reordered', changed, this);
    }

    // The screen being locked switches this off for a while, so what stays is
    // left as it is then.
    destroy(forGood) {
        manager().disconnectObject(this);
        if (this._later)
            GLib.source_remove(this._later);
        this._later = 0;
        if (forGood)
            all().forEach(workspace => workspace._talkosKept?.());
        this._preferences = null;
    }

    _bringBack() {
        const saved = this._settings.get_value(KEPT).deepUnpack().slice(0, MOST);
        if (broughtBack || !saved.length)
            return;
        broughtBack = true;
        // What was only there for its windows has none now.
        const wanted = saved.filter(([, , kept, home]) => kept || home);
        while (manager().get_n_workspaces() < wanted.length)
            manager().append_new_workspace(false, global.get_current_time());
        wanted.forEach(([number, name, kept, home], i) => {
            const workspace = manager().get_workspace_by_index(i);
            workspace._talkosNumber = number;
            workspace._talkosName = name;
            if (kept)
                keep(workspace);
            if (home) {
                this._home = workspace;
                workspace.activate(global.get_current_time());
            }
        });
    }

    _soon() {
        this._later ||= GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._later = 0;
            this._save();
            return false;
        });
    }

    // Where TalkOS is, or was last.
    _where() {
        const window = this._ours();
        if (window && !window.is_on_all_workspaces())
            this._home = window.get_workspace();
        if (!all().includes(this._home))
            this._home = null;
        return this._home;
    }

    _isPlain() {
        return all().every(one => !one._talkosNumber && !one._talkosName && !one._talkosKept);
    }

    _save() {
        // The numbers say nothing new when they count from left to right.
        if (all().every((one, i) => !one._talkosNumber || one._talkosNumber === i + 1))
            all().forEach(one => delete one._talkosNumber);
        if (this._isPlain()) {
            if (this._settings.get_value(KEPT).n_children()) {
                this._settings.reset(KEPT);
                this._preferences.reset(NAMES);
            }
            return;
        }
        const desktops = this.list().filter(one => !one.spare);
        // The next sign-in starts there. Without our window that is the one
        // with the lowest number, as it always was.
        const first = desktops.reduce((a, b) => b.number < a.number ? b : a);
        const home = this._where() ?? all()[first.at];
        const row = one => [one.number, one.name, one.kept, all()[one.at] === home];
        this._settings.set_value(KEPT, new GLib.Variant('a(usbb)', desktops.map(row)));
        this._preferences.set_strv(NAMES, desktops.map(one => one.name || `Desktop ${one.number}`));
    }

    // From left to right.
    list() {
        const here = manager().get_active_workspace();
        const own = this._isPlain() ? this._preferences.get_strv(NAMES) : [];
        const taken = new Set(all().map(one => one._talkosNumber));
        const last = manager().get_n_workspaces() - 1;
        const home = this._where();
        let next = 1;
        return all().map((one, at) => {
            while (!one._talkosNumber && taken.has(next))
                next++;
            const theirs = NOT_A_NAME.test(own[at] ?? '') ? '' : own[at] ?? '';
            return {
                at,
                number: one._talkosNumber || next++,
                name: one._talkosName || theirs,
                kept: !!one._talkosKept,
                // There is always one more than is in use.
                spare: Meta.prefs_get_dynamic_workspaces() && at === last && at > 0 &&
                    one !== here && !one._talkosKept && !windowsOn(one).length,
                home: one === home,
            };
        });
    }

    // Counted from 0, or -1 when there is no such one.
    at(number) {
        return this.list().find(one => one.number === number)?.at ?? -1;
    }

    number(at) {
        return this.list()[at]?.number ?? 0;
    }

    label(at) {
        const one = this.list()[at];
        return one?.name || `Desktop ${one?.number ?? at + 1}`;
    }

    // From here on every one keeps the number that it has now.
    _settle() {
        for (const one of this.list()) {
            if (one.spare)
                continue;
            all()[one.at]._talkosNumber = one.number;
            all()[one.at]._talkosName ||= one.name;
        }
    }

    // What is asked for, with numbers as in list(): "make" with "end",
    // "start", "before 2" or "after 2" and a name, "rename", "close", "move"
    // with "before 2" or "after 2", and "swap" with another number. What comes
    // back is the number of the desktop that it was about, or 0.
    change(what, which, value, go) {
        const one = this.list().find(it => it.number === Number(which));
        switch (what) {
        case 'make':
            return this._make(which, value, go);
        case 'rename':
            if (!one)
                return 0;
            this._settle();
            all()[one.at]._talkosNumber = one.number;
            all()[one.at]._talkosName = value;
            keep(all()[one.at]);
            break;
        case 'close':
            if (!one || !this._close(one))
                return 0;
            break;
        case 'keep':
        case 'let-go':
            if (!one)
                return 0;
            if (what === 'keep')
                keep(all()[one.at]);
            else
                all()[one.at]._talkosKept?.();
            break;
        case 'move': {
            const to = this._place(value);
            if (!one || to < 0)
                return 0;
            this._settle();
            // It leaves a gap where it was.
            manager().reorder_workspace(all()[one.at], to > one.at ? to - 1 : to);
            break;
        }
        case 'swap': {
            const other = this.list().find(it => it.number === Number(value));
            if (!one || !other || one === other)
                return 0;
            this._settle();
            const [left, right] = [one, other].sort((a, b) => a.at - b.at)
                .map(it => all()[it.at]);
            const [from, to] = [left.index(), right.index()];
            manager().reorder_workspace(right, from);
            manager().reorder_workspace(left, to);
            break;
        }
        default:
            return 0;
        }
        this._save();
        return one.number;
    }

    _place(where) {
        const inUse = this.list().filter(one => !one.spare).length;
        const [side, number] = where.split(' ');
        if (side === 'start')
            return 0;
        if (side === 'end')
            return inUse;
        const next = this.at(Number(number));
        return next < 0 ? -1 : next + (side === 'after' ? 1 : 0);
    }

    _make(where, name, go) {
        const to = this._place(where);
        if (to < 0 || manager().get_n_workspaces() >= MOST)
            return 0;
        const before = this.list();
        this._settle();
        // The empty one that waits at the end is as new as any.
        const spare = before.findLast(one => one.spare);
        let made = spare && to === spare.at ? all()[spare.at] : null;
        if (!made) {
            made = manager().append_new_workspace(false, global.get_current_time());
            manager().reorder_workspace(made, to);
        }
        const taken = before.filter(one => !one.spare).map(one => one.number);
        let number = 1;
        while (taken.includes(number))
            number++;
        made._talkosNumber = number;
        made._talkosName = name;
        keep(made);
        if (go)
            made.activate(global.get_current_time());
        this._save();
        return number;
    }

    // No window goes with it: they move over to the one beside it.
    _close(one) {
        const inUse = this.list().filter(it => !it.spare);
        if (inUse.length < 2 || one.spare)
            return false;
        this._settle();
        const gone = all()[one.at];
        const beside = all()[one.at > 0 ? one.at - 1 : 1];
        for (const window of windowsOn(gone))
            window.change_workspace(beside);
        gone._talkosKept?.();
        if (manager().get_active_workspace() === gone)
            beside.activate(global.get_current_time());
        manager().remove_workspace(gone, global.get_current_time());
        return true;
    }
}
