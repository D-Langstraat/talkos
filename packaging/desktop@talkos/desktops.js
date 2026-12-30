// ============================================================================
// File: packaging/desktop@talkos/desktops.js
// Module: Desktops (GNOME extension)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The desktops, each one with a number that stays its own. A new one to the
// left of all others makes no "desktop 2" out of what was desktop 1 a moment
// ago. One that somebody made or gave a name stays when it's empty, and is
// there again at the next sign-in, until they close it.
//
//   - GNOME calls a desktop a "workspace" and only knows its place in the row.
//     What we know beyond that is written on GNOME's own objects, in fields
//     that start with "_talkos", and saved in the settings of the extension.
//   - "at" is always a place in the row, counted from 0. "number" is what
//     people see, counted from 1. The two are often not the same.
//   - A desktop can have a role: "paco" for the TalkOS window, "web" for web
//     pages, and "work" for everything else. Only one desktop has each role.
//   - Fits in: extension.js makes one of these and passes on what is asked.
// ============================================================================

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

// The names of the settings that this file reads and writes.
const KEPT = 'kept-desktops';
const NAMES = 'workspace-names';
// What a desktop is for: "paco", "web" or "work", and whether it was made for that.
const ROLES = 'desktop-roles';
const BEFORE = 'spaces-before';
// GNOME gives names like these by itself. Nobody chose them.
const NOT_A_NAME = /^(Desktop|Workspace) \d+$/;
const MOST = 36;
const A_DAY = 86400;

// The screen being locked switches this off as well, and nothing goes then.
let broughtBack = false;

const manager = () => global.workspace_manager;
const all = () => Array.from({length: manager().get_n_workspaces()},
    (_, i) => manager().get_workspace_by_index(i));

// The windows that are really on this desktop, without those that are on all of
// them or that the dock does not show.
function windowsOn(workspace) {
    return workspace.list_windows()
        .filter(window => !window.is_on_all_workspaces() && !window.is_skip_taskbar());
}

// GNOME takes away what is empty, unless something is about to open there. This
// is that sign, and GNOME may use it for its own moments in between.
function keep(workspace) {
    if (workspace._talkosKept)
        return;
    // A timer that does nothing. GNOME only looks whether there is one.
    const wait = () => GLib.timeout_add_seconds(GLib.PRIORITY_LOW, A_DAY, () => true);
    let theirs = workspace._keepAliveId ?? 0;
    let ours = theirs ? 0 : wait();
    // GNOME's own field is replaced by one with a getter and a setter, so it
    // looks set at all times, and what GNOME writes into it still works.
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

// ============================================================================
// The Class: Start and End
// ============================================================================

// All that can be done with the desktops. The methods with a "_" in front are
// for use in here.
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
        if (forGood) {
            this.onlyTheReal(false);
            // What was there is still written down, and comes back from there
            // when this is switched on again: GNOME takes the empty ones away.
            for (const workspace of all()) {
                workspace._talkosKept?.();
                for (const mark of ['Number', 'Name', 'Role', 'Made'])
                    delete workspace[`_talkos${mark}`];
            }
            broughtBack = false;
        }
        this._preferences = null;
    }

    // Makes the desktops of the last sign-in again, with their numbers, names
    // and roles. It only does so once for each sign-in, see broughtBack.
    _bringBack() {
        const saved = this._settings.get_value(KEPT).deepUnpack().slice(0, MOST);
        if (broughtBack || !saved.length)
            return;
        broughtBack = true;
        // What was only there for its windows has none now.
        const wanted = saved.filter(([, , kept, home]) => kept || home);
        const roles = this._settings.get_value(ROLES).deepUnpack();
        while (manager().get_n_workspaces() < wanted.length)
            manager().append_new_workspace(false, global.get_current_time());
        const his = roles.find(([, role]) => role === 'paco')?.[0];
        wanted.forEach(([number, name, kept, wasHome], i) => {
            // One that he has to himself is where a day starts.
            const home = his === undefined ? wasHome : number === his;
            const workspace = manager().get_workspace_by_index(i);
            workspace._talkosNumber = number;
            workspace._talkosName = name;
            const role = roles.find(([of]) => of === number);
            if (role)
                [, workspace._talkosRole, workspace._talkosMade] = role;
            if (kept)
                keep(workspace);
            if (home) {
                this._home = workspace;
                workspace.activate(global.get_current_time());
            }
        });
    }

    // Saves a moment later. Several changes at once are saved together.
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

    // Tells whether nothing here is different from plain GNOME. Then nothing
    // has to be saved either.
    _isPlain() {
        return all().every(one => !one._talkosNumber && !one._talkosName && !one._talkosKept &&
            !one._talkosRole);
    }

    // Writes everything down for the next sign-in, and gives GNOME the names
    // for its own overview.
    _save() {
        // The numbers say nothing new when they count from left to right.
        if (all().every((one, i) => !one._talkosNumber || one._talkosNumber === i + 1))
            all().forEach(one => delete one._talkosNumber);
        if (this._isPlain()) {
            if (this._settings.get_value(KEPT).n_children()) {
                this._settings.reset(KEPT);
                this._settings.reset(ROLES);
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
        const roles = desktops.filter(one => one.role)
            .map(one => [one.number, one.role, !!all()[one.at]._talkosMade]);
        this._settings.set_value(ROLES, new GLib.Variant('a(usb)', roles));
        this._preferences.set_strv(NAMES, desktops.map(one => one.name || `Desktop ${one.number}`));
    }

    // All desktops from left to right, as a list of plain objects. One without a
    // number gets the lowest one that is free, and that is not written down yet.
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
                role: one._talkosRole ?? '',
                // There is always one more than is in use.
                spare: Meta.prefs_get_dynamic_workspaces() && at === last && at > 0 &&
                    one !== here && !one._talkosKept && !windowsOn(one).length,
                home: one === home,
            };
        });
    }

    // The place of the desktop with this number, counted from 0, or -1 when there
    // is no such one.
    at(number) {
        return this.list().find(one => one.number === number)?.at ?? -1;
    }

    // The other way around: the number of the desktop at this place, or 0.
    number(at) {
        return this.list()[at]?.number ?? 0;
    }

    // What people see for the desktop at this place: its name, or "Desktop 2".
    label(at) {
        const one = this.list()[at];
        return one?.name || `Desktop ${one?.number ?? at + 1}`;
    }

    // Ubuntu keeps an empty one ready at the end, which looks like one too many
    // beside three that each have a name. With `yes` only the real ones are
    // there. From then on the desktop itself counts along when one is made or
    // closed. Otherwise Ubuntu counts again as it did before.
    onlyTheReal(yes) {
        const mutter = new Gio.Settings({schema_id: 'org.gnome.mutter'});
        const counts = [[mutter, 'dynamic-workspaces'], [this._preferences, 'num-workspaces']];
        const before = this._settings.get_value(BEFORE).deepUnpack();
        const holds = 'held' in before;
        // Somebody said otherwise in Ubuntu's settings since.
        if (holds && yes && mutter.get_boolean('dynamic-workspaces')) {
            this._settings.reset(BEFORE);
            this._settings.set_boolean('spare-desktop', true);
            return;
        }
        if (yes === holds || yes && !mutter.get_boolean('dynamic-workspaces'))
            return;
        if (yes) {
            const now = {held: new GLib.Variant('b', true)};
            for (const [where, key] of counts) {
                const value = where.get_user_value(key);
                if (value)
                    now[key] = value;
            }
            this._settings.set_value(BEFORE, new GLib.Variant('a{sv}', now));
            // The number first: it counts as soon as the other one is off.
            const real = this.list().filter(one => !one.spare).length;
            this._preferences.set_int('num-workspaces', Math.max(real, 1));
            mutter.set_boolean('dynamic-workspaces', false);
            return;
        }
        for (const [where, key] of counts) {
            if (before[key])
                where.set_value(key, before[key]);
            else
                where.reset(key);
        }
        this._settings.reset(BEFORE);
    }

    // ============================================================================
    // What Each One Is For
    // ============================================================================

    // The desktop with this role, or null.
    withRole(role) {
        return all().find(one => one._talkosRole === role) ?? null;
    }

    // Gives a desktop its role. `made` says whether it was made just for that. One
    // desktop is for one thing, so another one that had the role is a plain one now.
    _give(workspace, role, made) {
        const before = this.withRole(role);
        if (before && before !== workspace) {
            before._talkosRole = '';
            before._talkosMade = false;
        }
        workspace._talkosRole = role;
        workspace._talkosMade = made;
        keep(workspace);
    }

    // Sets the three desktops up: his own beside the one with everything that is
    // open, which stays where it is, and one for the web on his other side. The
    // list holds the names for the three.
    layOut([web, paco, work]) {
        const plain = this._isPlain();
        const here = this._where() ?? manager().get_active_workspace();
        const usual = this.withRole('work') ?? here;
        if (!this.withRole('work')) {
            this._give(usual, 'work', !this.list()[usual.index()].name);
            usual._talkosName ||= work;
        }
        const [his, newOne] = this._before(usual, paco);
        if (!his)
            return;
        this._give(his, 'paco', newOne);
        if (this._settings.get_boolean('web-apart'))
            this._giveTheWebOne(web);
        // Nobody has got used to a number yet, so they count from the left.
        if (plain)
            all().forEach(one => delete one._talkosNumber);
        this._save();
    }

    // Finds or makes a desktop with this name, to the left of `workspace`.
    // Returns it together with whether it is new, or null when there is no
    // room.
    _before(workspace, name) {
        // Somebody may have made one with that name already.
        const theirs = this.list().find(one => !one.role && !one.spare &&
            one.name.toLowerCase() === name.toLowerCase());
        if (theirs)
            return [all()[theirs.at], false];
        const number = this._make(`before ${this.number(workspace.index())}`, name, false);
        return number ? [all()[this.at(number)], true] : [null, false];
    }

    // Finds or makes the desktop for web pages, to the left of his own.
    _giveTheWebOne(name) {
        const his = this.withRole('paco');
        const [pages, isNew] = his ? this._before(his, name) : [null, false];
        if (pages)
            this._give(pages, 'web', isNew);
    }

    // The web gets a desktop, or goes back to where everything else is. What
    // is open on it moves over.
    webApart(apart, name) {
        const web = this.withRole('web');
        if (apart === !!web)
            return;
        if (apart) {
            this._giveTheWebOne(name);
        } else {
            const made = web._talkosMade;
            const work = this.withRole('work');
            web._talkosRole = '';
            web._talkosMade = false;
            for (const window of work ? windowsOn(web) : [])
                window.change_workspace(work);
            if (made && work && web === manager().get_active_workspace())
                work.activate(global.get_current_time());
            if (made)
                this._close(this.list()[web.index()]);
        }
        this._save();
    }

    // Whatever they call one of the three, it has that name the next time too.
    _nameStays(role, name) {
        const at = ['web', 'paco', 'work'].indexOf(role);
        if (at < 0 || !name)
            return;
        const names = this._settings.get_strv('own-names');
        names[at] = name;
        this._settings.set_strv('own-names', names);
    }

    // Those that were made for it go, with their windows moved over, and what
    // was there before is a plain desktop again.
    takeDown() {
        for (const role of ['web', 'paco', 'work']) {
            const workspace = this.withRole(role);
            if (!workspace)
                continue;
            const made = workspace._talkosMade;
            workspace._talkosRole = '';
            workspace._talkosMade = false;
            if (made && role === 'work') {
                workspace._talkosName = '';
                workspace._talkosKept?.();
            } else if (made) {
                const work = this.withRole('work');
                for (const window of work ? windowsOn(workspace) : [])
                    window.change_workspace(work);
                // The last one there is stays, as a plain one.
                if (!this._close(this.list()[workspace.index()])) {
                    workspace._talkosName = '';
                    workspace._talkosKept?.();
                }
            }
        }
        if (all().every(one => !one._talkosName && !one._talkosKept))
            all().forEach(one => delete one._talkosNumber);
        this._save();
    }

    // ============================================================================
    // Changes That People Ask For
    // ============================================================================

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
            this._nameStays(one.role, value);
            break;
        case 'close':
            if (!one)
                return 0;
            if (one.role === 'web') {
                this._settings.set_boolean('web-apart', false);
                break;
            }
            if (!this._close(one))
                return 0;
            break;
        case 'for': {
            // "None" for the web means that pages open with everything else.
            if (!['paco', 'web', 'work', 'none'].includes(value) || !one)
                return 0;
            this._settle();
            if (value === 'none')
                all()[one.at]._talkosRole = '';
            else
                this._give(all()[one.at], value, false);
            if (value === 'web')
                this._settings.set_boolean('web-apart', true);
            break;
        }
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

    // Turns "start", "end", "before 2" or "after 2" into a place in the row, or
    // -1 when there is no desktop with that number.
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

    // Makes a desktop at `where` with this name, and shows it if `go` is true.
    // Returns its number, or 0 when that is not possible.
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

    // Closes one desktop. No window goes with it: they move over to the one beside
    // it. Returns false for the only one there is and for the empty one at the end.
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

// END OF FILE
