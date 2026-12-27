// Windows that are on their way, and where each of them belongs.
//
// An app can take seconds to start. What was asked for is written down before
// it does, so its window goes to the right desktop and the right half when it
// comes, however long that takes.

import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

// Longer than any app takes, and short enough that the next window someone
// opens by hand is left alone.
const PATIENCE = 90 * 1000000;

export class Arrivals {
    // `put(window, desktop, how)` does what was asked for.
    constructor(put) {
        this._put = put;
        this._awaited = [];
        this._later = new Set();
        global.display.connectObject('window-created', (_, window) => {
            const actor = window.get_compositor_private();
            // Before the first frame it has no size and no place yet, and the
            // desktop would put it in the middle after us.
            actor?.connectObject('first-frame', () => this._soon(window), this);
        }, this);
    }

    // Not while that frame is still being drawn. The desktop goes down when a
    // window leaves for another workspace in the middle of it.
    _soon(window) {
        const id = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            this._later.delete(id);
            if (window.get_compositor_private())
                this._came(window);
            return GLib.SOURCE_REMOVE;
        });
        this._later.add(id);
    }

    // The next window of an app, or of any app when it has no name.
    expect(app, desktop, how) {
        const now = GLib.get_monotonic_time();
        this._awaited = this._awaited.filter(one => one.until > now);
        this._awaited.push({app, desktop, how, until: now + PATIENCE});
    }

    // Whether somebody asked for a place for this one.
    awaits(window) {
        const now = GLib.get_monotonic_time();
        const app = Shell.WindowTracker.get_default().get_window_app(window)?.get_name() ?? '';
        return this._awaited.some(one => one.until > now && (!one.app || !app || one.app === app));
    }

    destroy() {
        this._later.forEach(id => GLib.source_remove(id));
        this._later.clear();
        global.display.disconnectObject(this);
        for (const actor of global.get_window_actors())
            actor.disconnectObject(this);
        this._awaited = [];
    }

    _came(window) {
        const now = GLib.get_monotonic_time();
        this._awaited = this._awaited.filter(one => one.until > now);
        const ours = window.get_wm_class() === 'talkos-overlay';
        if (!this._awaited.length || ours || window.get_window_type() !== Meta.WindowType.NORMAL)
            return;
        const app = Shell.WindowTracker.get_default().get_window_app(window)?.get_name() ?? '';
        const at = this._awaited.findIndex(one => !one.app || !app || one.app === app);
        if (at < 0)
            return;
        const [{desktop, how}] = this._awaited.splice(at, 1);
        this._put(window, desktop, how);
    }
}
