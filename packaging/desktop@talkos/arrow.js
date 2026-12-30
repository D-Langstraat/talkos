// ============================================================================
// File: packaging/desktop@talkos/arrow.js
// Module: Desktop Arrow (GNOME extension)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// One click to the next desktop, always in the same spot of the screen: at the
// right end of the row that TalkOS has on top. On the next desktop the way back
// is in that very spot. It only changes the view, no window moves.
//
//   - Fits in: extension.js makes one of these and calls update() when
//     something changed that the signals here do not tell.
//   - The arrow is a part of the desktop and not of the TalkOS window. That is
//     how it can be on a desktop where that window is not.
//   - The settings can put it on the left side or leave it out.
// ============================================================================

import Meta from 'gi://Meta';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// As wide and as high as what TalkOS leaves free for it in its row.
export const SIDE = 28;
const FROM_THE_EDGE = 8;
// As high as the time in that row.
const FROM_THE_TOP = 4;
// How high the bar on top of a window is, with the buttons that close it.
const TITLE = 48;

// The button itself, with everything that has to be watched to keep it in the
// right place.
export class Arrow {
    // `ours` finds our own window, `isBig` says whether one fills the screen,
    // and `desktops` knows what each one is called.
    constructor(settings, ours, isBig, desktops) {
        this._settings = settings;
        this._desktops = desktops;
        this._ours = ours;
        this._isBig = isBig;
        this._icon = new St.Icon({icon_size: 16});
        this._button = new St.Button({
            style_class: 'talkos-arrow',
            child: this._icon,
            width: SIDE,
            height: SIDE,
            can_focus: true,
            visible: false,
        });
        this._button.connect('clicked', () => this._go());
        Main.layoutManager.addTopChrome(this._button);
        const soon = () => this._soon();
        global.workspace_manager.connectObject(
            'active-workspace-changed', soon, 'notify::n-workspaces', soon, this);
        global.display.connectObject(
            'window-created', (_display, window) => this._follow(window),
            'in-fullscreen-changed', soon,
            'workareas-changed', soon, 'notify::focus-window', soon, this);
        Main.overview.connectObject('showing', soon, 'hidden', soon, this);
        settings.connectObject('changed::desktop-arrow', soon,
            'changed::desktop-arrow-side', soon, this);
        global.get_window_actors().forEach(actor => this._follow(actor.meta_window));
        this._soon();
    }

    // An app opens in one place and is put in another a moment later, and what
    // lay under it is free again.
    _follow(window) {
        const soon = () => this._soon();
        window.connectObject('position-changed', soon, 'size-changed', soon,
            'unmanaged', soon, this);
        this._soon();
    }

    // Lets go of every signal and removes the button from the screen.
    destroy() {
        this._settings.disconnectObject(this);
        global.get_window_actors().forEach(actor => actor.meta_window?.disconnectObject(this));
        global.workspace_manager.disconnectObject(this);
        global.display.disconnectObject(this);
        Main.overview.disconnectObject(this);
        if (this._later)
            global.compositor.get_laters().remove(this._later);
        this._later = 0;
        Main.layoutManager.removeChrome(this._button);
        this._button.destroy();
        this._button = null;
    }

    // Once per picture, however many things changed for it.
    _soon() {
        this._later ||= global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._later = 0;
            this._look();
            return false;
        });
    }

    // For extension.js: look again soon whether and where the arrow belongs.
    update() {
        this._soon();
    }

    // Where a click goes. The last desktop is always empty and only counts
    // while there is no other one to go to.
    _to() {
        const manager = global.workspace_manager;
        const at = manager.get_active_workspace_index();
        const spare = i => this._desktops.list()[i]?.spare ?? false;
        let last = manager.get_n_workspaces() - 1;
        if (Meta.prefs_get_dynamic_workspaces()) {
            while (last > 1 && spare(last))
                last--;
        }
        if (at < last)
            return at + 1;
        // Back to where TalkOS is, or to the one before.
        const window = this._ours();
        const home = window && !window.is_on_all_workspaces()
            ? window.get_workspace().index() : at - 1;
        return home < at ? home : at - 1;
    }

    // A click: shows the desktop that _to() gives, if there is one.
    _go() {
        const to = this._to();
        if (to >= 0)
            global.workspace_manager.get_workspace_by_index(to)
                .activate(global.get_current_time());
    }

    // Tells whether the arrow should be there at all. `window` is the TalkOS
    // window or nothing. It has to fill the screen, since the arrow stands in
    // its row.
    _wanted(window) {
        // With a desktop of its own the window has two arrows of its own.
        if (this._settings.get_string('own-desktop') === 'own')
            return false;
        return this._settings.get_boolean('desktop-arrow') && !Main.overview.visible &&
            !!window && !window.minimized && this._isBig(window) && this._to() >= 0;
    }

    // Works out whether the arrow shows, where it stands and which way it
    // points, and sets the button to that.
    _look() {
        if (!this._button)
            return;
        const window = this._ours();
        if (!this._wanted(window)) {
            this._button.hide();
            return;
        }
        const manager = global.workspace_manager;
        const monitor = Main.layoutManager.primaryIndex;
        const active = manager.get_active_workspace();
        const here = window.located_on_workspace(active);
        // Sorted from the front to the back, so the first one that fits below
        // is the one that people see there.
        const above = global.display.sort_windows_by_stacking(active.list_windows()
            .filter(one => !one.minimized && one.get_monitor() === monitor &&
                // The icons on the desktop are in a window too.
                one.get_window_type() !== Meta.WindowType.DESKTOP)).reverse();
        // Somebody's film or game, or something large in front of us.
        const film = above.some(one => one !== window && one.fullscreen);
        if (film) {
            this._button.hide();
            return;
        }
        const area = window.get_frame_rect();
        const right = this._settings.get_string('desktop-arrow-side') !== 'left';
        const x = right ? area.x + area.width - FROM_THE_EDGE - SIDE : area.x + FROM_THE_EDGE;
        let y = area.y + FROM_THE_TOP;
        // Under the bar of a window that has its own buttons there.
        const work = Main.layoutManager.getWorkAreaForMonitor(monitor);
        const covers = one => {
            const rect = one.get_frame_rect();
            return rect.x < x + SIDE && rect.x + rect.width > x &&
                rect.y < y + SIDE && rect.y + rect.height > y;
        };
        const front = above.find(covers);
        if (front !== window || !here) {
            y = Math.max(y, work.y + FROM_THE_TOP);
            if (front && front !== window)
                y = Math.max(y, front.get_frame_rect().y + TITLE + FROM_THE_EDGE);
        }
        const forward = this._to() > manager.get_active_workspace_index();
        this._icon.icon_name = forward ? 'go-next-symbolic' : 'go-previous-symbolic';
        this._button.accessible_name = this._desktops.label(this._to());
        this._button.set_position(Math.round(x), Math.round(y));
        this._button.show();
    }
}

// END OF FILE
