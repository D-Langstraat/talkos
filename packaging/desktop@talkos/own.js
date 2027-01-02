// A desktop of TalkOS's own. It has that one all to itself, the web has
// another, and everything else opens on a usual one: what someone asks takes
// no room from their work, and nothing opens on top of what they ask.
//
// Which desktop is for what goes with the desktop and not with its place, so
// it holds when they are moved or get another name. Everything that this mode
// has another way is kept for each of the two ways, and going back brings all
// of it back.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Ways} from './ways.js';

const DOCK_NAME = 'dashtodockContainer';
const DOCK_SCHEMA = 'org.gnome.shell.extensions.dash-to-dock';
const OUR_APP = 'talkos.desktop';
// What each of the two ways has for itself.
const PER_WAY = ['window-place', 'height-share', 'width-share', 'window-rect', 'window-above',
    'window-everywhere', 'hide-top-bar', 'show-clock', 'move-clock', 'clock-corner', 'task-bar'];
// How it starts here: he fills his desktop, and the other one is as usual.
const AT_FIRST = {
    'window-place': new GLib.Variant('s', 'whole'),
    'window-above': new GLib.Variant('b', false),
    'window-everywhere': new GLib.Variant('b', false),
    'hide-top-bar': new GLib.Variant('b', false),
    'show-clock': new GLib.Variant('b', false),
    'move-clock': new GLib.Variant('b', false),
    'task-bar': new GLib.Variant('s', 'placed'),
};
// Boxes that belong to what opened them, though they don't say so.
const HELPERS = /^(zenity|xdg-desktop-portal|org\.gnome\.shell|gcr-|polkit|gjs$)/i;
// Files opens the window that asks where to save, for every program. All of
// its other windows say which one of its own they are.
const asksWhere = window => /nautilus/i.test(window.get_wm_class() ?? '') &&
    !window.get_gtk_window_object_path();
const SLIDE = 120;
// What starts by itself at a sign-in goes to its desktop without anybody. In
// seconds: when it starts, and when the last window of it is there.
const SETTLES = 20;
const AT_LAST = 120;

const manager = () => global.workspace_manager;

// On its way out it counts as gone, or what waits for that comes too late.
const overviewIsUp = () => Main.overview.visibleTarget ?? Main.overview.visible;

// For how many seconds a program runs.
function ageOf(pid) {
    const read = path => new TextDecoder().decode(GLib.file_get_contents(path)[1]);
    try {
        // Its name comes before that, and may hold anything.
        const after = read(`/proc/${pid}/stat`).split(') ').at(-1).split(' ');
        return Number(read('/proc/uptime').split(' ')[0]) - Number(after[19]) / 100;
    } catch {
        return 0;
    }
}

// What a program was started with.
function saidTo(pid) {
    try {
        const all = GLib.file_get_contents(`/proc/${pid}/cmdline`)[1];
        return new TextDecoder().decode(all).split('\0');
    } catch {
        return [];
    }
}

function isBrowser(app) {
    const info = app?.get_app_info?.();
    const kinds = info?.get_categories?.() ?? '';
    return kinds.split(';').includes('WebBrowser');
}

function middleOf(names) {
    // The trash and the button for all apps stand behind them.
    return Math.min(names.length - 1, Math.floor((names.length + 2) / 2));
}

// Whether the icons stand as they were left. A new one joins at the end by
// itself, so one that is anywhere else was put there by somebody.
function asWeLeftIt(now, ours) {
    const left = ours.filter(name => now.includes(name));
    const joined = now.filter(name => !ours.includes(name));
    return left.length > 1 && now.join() === [...left, ...joined].join();
}

export class OwnDesktop {
    // `ours` finds our window, `open` starts it, `awaits` says whether a new
    // window has a place that somebody asked for.
    constructor(settings, desktops, {ours, isOurs, open, openSettings, awaits, maximize,
        asWindow}) {
        Object.assign(this, {_settings: settings, _desktops: desktops, _ours: ours,
            _isOurs: isOurs, _openOurs: open, _awaits: awaits, _maximize: maximize,
            _asWindow: asWindow});
        this._since = GLib.get_monotonic_time();
        this._bared = new Map();
        this._ways = new Ways(settings, {
            besides: () => this._besides(manager().get_active_workspace()),
            // Every name that can stand there.
            names: () => ['paco', 'web', 'work'].map(role => this.role(role))
                .filter(one => one).map(one => this._desktops.label(one.index())),
            go: right => this.aside(right),
            openSettings,
        });
        this._goRound();
        const look = () => this._look(true);
        manager().connectObject('active-workspace-changed', () => this._went(), this);
        // The dock has ideas of its own about when the overview is over, so once
        // more after it.
        Main.overview.connectObject('showing', look, 'hiding', look, 'hidden', () => {
            look();
            this._soon();
        }, this);
        // In its first picture a window is still too small to be seen. Moving
        // it has to wait for the end of that, or the desktop goes down.
        this._turns = new Set();
        global.window_manager.connectObject('map', (_, actor) => {
            const window = actor.meta_window;
            const id = GLib.idle_add(GLib.PRIORITY_HIGH, () => {
                this._turns.delete(id);
                if (window.get_compositor_private())
                    this._came(window);
                return GLib.SOURCE_REMOVE;
            });
            this._turns.add(id);
        }, this);
        Main.layoutManager.uiGroup.connectObject('child-added', (_, child) => {
            // The dock is made anew when it moves, and comes into sight.
            if (child.get_name() === DOCK_NAME)
                this._soon();
        }, this);
        settings.connectObject('changed::own-desktop', () => this._apply(),
            'changed::web-apart', () => {
                if (this.on)
                    desktops.webApart(settings.get_boolean('web-apart'), settings.get_strv('own-names')[0]);
            },
            'changed::spare-desktop', () =>
                desktops.onlyTheReal(this.on && !settings.get_boolean('spare-desktop')),
            'changed::bare-desktops', () => this._soon(),
            'changed::way-buttons', () => this._soon(),
            'changed::hide-top-bar', () => this._soon(),
            'changed::kept-desktops', () => {
                if (this.on)
                    this._dockLikeTheDesktops(false);
                this._soon();
            }, this);
        this._here = manager().get_active_workspace();
        this._apply();
    }

    destroy() {
        this._turns.forEach(id => GLib.source_remove(id));
        this._turns.clear();
        manager().disconnectObject(this);
        Main.overview.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.layoutManager.uiGroup.disconnectObject(this);
        this._settings.disconnectObject(this);
        if (this._later)
            GLib.source_remove(this._later);
        this._later = 0;
        this._watched?.forEach(piece => piece.disconnectObject(this));
        this._injected.clear();
        this._ways.destroy();
        this._cover([]);
        this._show();
    }

    get on() {
        return this._settings.get_string('own-desktop') === 'own';
    }

    // The bar is on every desktop, with the time and the ways to the others.
    get hasTheBar() {
        return this.on && this._ways.on;
    }

    // Which of the two this button of the mouse opens on the time.
    opensCalendar(right) {
        return this._ways.opensCalendar(right);
    }

    // His desktop, the one for the web, and the usual one. Without one for the
    // web, web pages open where everything else does.
    role(name) {
        return this._desktops.withRole(name) ??
            (name === 'web' ? this._desktops.withRole('work') : null);
    }

    // The number of the place where a window may really go. A browser never goes
    // on his desktop: for that one it gets its own, or the usual one.
    placeFor(window, there) {
        const paco = this.on ? this._desktops.withRole('paco') : null;
        if (!paco || there !== paco.index() ||
            !isBrowser(Shell.WindowTracker.get_default().get_window_app(window)))
            return there;
        return this.role('web')?.index() ?? there;
    }

    // -- one way or the other ----------------------------------------------

    _apply() {
        const on = this.on;
        const loaded = this._settings.get_string('way-loaded') === 'own';
        if (on && !this._desktops.withRole('paco'))
            this._desktops.layOut(this._settings.get_strv('own-names'));
        if (on !== loaded) {
            this._swap(on);
            if (!on)
                this._leave();
        }
        const window = this._ours();
        if (on && window) {
            this.home(window);
            if (!loaded)
                this.comes();
        }
        if (on)
            this._dockLikeTheDesktops(!loaded);
        this._desktops.onlyTheReal(on && !this._settings.get_boolean('spare-desktop'));
        this._soon();
    }

    // What the other way had comes back, and what this one had waits.
    _swap(on) {
        const all = new Gio.Settings({settings_schema: this._settings.settings_schema});
        const waits = all.get_value('other-way').deepUnpack();
        const now = {};
        for (const key of PER_WAY) {
            const value = all.get_user_value(key);
            if (value)
                now[key] = value;
        }
        const first = !Object.keys(waits).length;
        const next = first && on ? AT_FIRST : waits;
        // All at once, so that nobody sees half of it.
        all.delay();
        for (const key of PER_WAY) {
            if (next[key])
                all.set_value(key, next[key]);
            else
                all.reset(key);
        }
        all.set_value('other-way', new GLib.Variant('a{sv}', now));
        all.set_string('way-loaded', on ? 'own' : 'window');
        all.apply();
        this._dockBelow(on);
    }

    // Only a dock that sits wherever we left it. One that somebody gave a side
    // of its own stays there.
    _dockBelow(on) {
        if (!Gio.SettingsSchemaSource.get_default().lookup(DOCK_SCHEMA, true))
            return;
        const dock = new Gio.Settings({schema_id: DOCK_SCHEMA});
        const waits = this._settings.get_value('other-way').deepUnpack();
        const wasOurs = (waits['task-bar']?.unpack() ?? 'opposite') === 'opposite';
        if (on && wasOurs)
            dock.set_string('dock-position', 'BOTTOM');
    }

    // The dock reads like the desktops: with the web on the left, the browser
    // stands right before the taco and all others after it. Whoever put the
    // icons in another order keeps that.
    _dockLikeTheDesktops(first) {
        const shell = new Gio.Settings({schema_id: 'org.gnome.shell'});
        const now = shell.get_strv('favorite-apps');
        const wanted = this._likeTheDesktops(now);
        const ours = this._settings.get_strv('dock-after');
        if (!wanted || !first && !asWeLeftIt(now, ours) && now.join() !== wanted.join())
            return;
        if (ours.join() !== wanted.join()) {
            if (first)
                this._settings.set_strv('dock-before', now);
            this._settings.set_strv('dock-after', wanted);
        }
        if (now.join() !== wanted.join())
            shell.set_strv('favorite-apps', wanted);
    }

    // Null when there is nothing to say about it.
    _likeTheDesktops(names) {
        if (!names.includes(OUR_APP))
            return null;
        const browser = Gio.AppInfo.get_default_for_uri_scheme('https')?.get_id();
        const [web, paco, work] = ['web', 'paco', 'work'].map(role => this._desktops.withRole(role));
        if (!web || !paco || !names.includes(browser)) {
            const others = names.filter(name => name !== OUR_APP);
            if (others.length > 1)
                others.splice(middleOf(names), 0, OUR_APP);
            return others.length > 1 ? others : null;
        }
        const others = names.filter(name => name !== OUR_APP && name !== browser);
        return [[web, [browser]], [paco, [OUR_APP]], [work, others]]
            .sort(([a], [b]) => (a?.index() ?? Infinity) - (b?.index() ?? Infinity))
            .flatMap(([, there]) => there);
    }

    // Back to a window among the others. The desktops that were made for this
    // go again, and whatever is on them moves over.
    _leave() {
        const window = this._ours();
        const work = this._desktops.withRole('work');
        if (window && work)
            window.change_workspace(work);
        this._desktops.takeDown();
        const shell = new Gio.Settings({schema_id: 'org.gnome.shell'});
        const after = this._settings.get_strv('dock-after');
        if (after.length && after.join() === shell.get_strv('favorite-apps').join())
            shell.set_strv('favorite-apps', this._settings.get_strv('dock-before'));
        this._settings.reset('dock-before');
        this._settings.reset('dock-after');
        if (!window)
            return;
        this._asWindow(window);
        Main.activateWindow(window);
    }

    // -- windows -----------------------------------------------------------

    // Our window is on his desktop, wherever it came up.
    home(window) {
        const paco = this.role('paco');
        if (this.on && paco && window.get_workspace() !== paco) {
            window.unstick();
            window.change_workspace(paco);
        }
    }

    _came(window) {
        // The settings open where someone is, and he stays where he is.
        if (this.on && window && window === this._ours()) {
            this.home(window);
            if (this._wasOpened(window))
                this.comes();
        }
        if (!this.on || !window || window.get_window_type() !== Meta.WindowType.NORMAL ||
            window.get_transient_for() || window.is_skip_taskbar() ||
            window.is_on_all_workspaces() || this._isOurs(window) ||
            HELPERS.test(window.get_wm_class() ?? '') || asksWhere(window) || this._awaits(window) ||
            window.get_workspace() === null || this._known?.has(window))
            return;
        // Out of sight and back again is no new one.
        this._known ??= new WeakSet();
        this._known.add(window);
        const from = window.get_workspace();
        const web = isBrowser(Shell.WindowTracker.get_default().get_window_app(window));
        const special = [this.role('paco'), this._desktops.withRole('web')].includes(from);
        const to = web ? this.role('web') : special ? this.role('work') : null;
        if (!to)
            return;
        if (to === this._desktops.withRole('web'))
            this._maximize(window);
        if (to === from)
            return;
        window.change_workspace(to);
        if (!this._cameByItself(window) && from.active && this._settings.get_boolean('own-goes-along'))
            to.activate_with_focus(window, global.get_current_time());
    }

    // Whatever starts with the session takes nobody along, however late its
    // window comes.
    _cameByItself(window) {
        const since = (GLib.get_monotonic_time() - this._since) / 1000000;
        const idle = global.backend.get_core_idle_monitor().get_idletime() / 1000;
        if (idle >= since)
            return true;
        if (since > AT_LAST || window.get_startup_id?.())
            return false;
        return since < SETTLES || since - ageOf(window.get_pid()) < SETTLES;
    }

    // The taco was pressed while he wasn't running. One that begins again after
    // an update stays where he is, and so do they.
    _wasOpened(window) {
        const pid = window.get_pid();
        const idle = global.backend.get_core_idle_monitor().get_idletime() / 1000;
        return ageOf(pid) < 60 && idle < 60 && !this._cameByItself(window) &&
            !saidTo(pid).includes('--restart');
    }

    // To him from anywhere. False when there is no window, or it has the keys.
    comes() {
        const window = this._ours();
        const paco = this.role('paco');
        if (!window || !paco)
            return false;
        this.home(window);
        if (paco.active && window.has_focus() && !Main.overview.visible)
            return false;
        Main.overview.hide();
        if (window.minimized)
            window.unminimize();
        paco.activate_with_focus(window, global.get_current_time());
        return true;
    }

    // The same key again, or Esc: back to where they were.
    goesBack() {
        const paco = this.role('paco');
        if (!paco?.active)
            return false;
        const there = this._from && this._from !== paco && this._from.index() >= 0
            ? this._from : this.role('work');
        if (!there || there === paco)
            return false;
        there.activate(global.get_current_time());
        return true;
    }

    // To the desktop on that side of his. The one for the web starts the
    // browser when none is there yet, and never before someone goes there.
    aside(right) {
        // Where a second press comes in on the way there, that counts.
        const at = this._beside(manager().get_active_workspace(), right);
        const there = at >= 0 ? manager().get_workspace_by_index(at) : null;
        if (!there)
            return false;
        this._turnsTo = right ? Meta.MotionDirection.RIGHT : Meta.MotionDirection.LEFT;
        there.activate(global.get_current_time());
        this._turnsTo = null;
        if (there === this._desktops.withRole('web') && !there.list_windows().some(window =>
            window.get_window_type() === Meta.WindowType.NORMAL && !window.is_on_all_workspaces()))
            this._startTheBrowser();
        return true;
    }

    // The desktop beside one, and -1 for none. They go round, so that every way
    // leads somewhere. With two of them, one way is enough.
    _beside(workspace, right) {
        const at = workspace?.index() ?? -1;
        const all = this._desktops.list().map((one, i) => one.spare && i !== at ? -1 : i)
            .filter(i => i >= 0);
        const place = all.indexOf(at);
        if (place < 0 || all.length < 2)
            return -1;
        const to = place + (right ? 1 : -1);
        if (all.length === 2)
            return all[to] ?? -1;
        return all.at(to % all.length);
    }

    // What the two buttons on top of a desktop say, from left to right. Empty
    // for a side where there is nothing.
    _besides(workspace) {
        if (!this.on || !this._settings.get_boolean('way-buttons'))
            return ['', ''];
        return [false, true].map(right => {
            const at = this._beside(workspace, right);
            return at >= 0 ? this._desktops.label(at) : '';
        });
    }

    // From the last one to the first, the picture still slides the way that
    // the button points.
    _goRound() {
        const moves = Object.getPrototypeOf(Main.wm._workspaceAnimation ?? {});
        this._injected = new InjectionManager();
        if (!moves?.animateSwitch)
            return;
        const ours = this;
        this._injected.overrideMethod(moves, 'animateSwitch', usual => function (from, to, way, ...rest) {
            return usual.call(this, from, to, ours._turnsTo ?? way, ...rest);
        });
    }

    _startTheBrowser() {
        const info = Gio.AppInfo.get_default_for_uri_scheme('https');
        const app = info && Shell.AppSystem.get_default().lookup_app(info.get_id());
        // One that runs already comes over with a new window of its own.
        if (app?.get_n_windows())
            app.open_new_window(-1);
        else
            app?.activate();
    }

    _went() {
        const now = manager().get_active_workspace();
        if (this._here !== now)
            this._from = this._here;
        this._here = now;
        this._look(true);
        // Nobody finds an empty desktop where he should be.
        if (this.on && now === this.role('paco')) {
            const window = this._ours();
            if (!window)
                this._openOurs();
            else if (window.minimized)
                window.unminimize();
        }
    }

    // -- the dock and the top bar ------------------------------------------

    _soon() {
        this._later ||= GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            this._later = 0;
            this._look(false);
            return GLib.SOURCE_REMOVE;
        });
    }

    // The bar with the ways is there on all of them.
    _pieces(all) {
        const dock = Main.layoutManager.uiGroup.get_children().find(a => a.get_name() === DOCK_NAME);
        const bar = all || !this._ways.on ? Main.layoutManager.panelBox : null;
        return [dock, bar].filter(piece => piece);
    }

    // On his desktop and the one for the web there is no dock, and windows get
    // its room. Nothing in its settings is changed, so a crash or taking this
    // out leaves it as it was.
    look() {
        this._look(true);
    }

    // With him put away his is one like any other, and the taco is there to
    // bring him back.
    _bareOnes() {
        const down = this._ours()?.minimized;
        const all = !this.on ? [] : this._settings.get_strv('bare-desktops')
            .filter(name => name !== 'paco' || !down)
            .map(name => this._desktops.withRole(name)).filter(one => one);
        const paco = this.on ? this._desktops.withRole('paco') : null;
        return {all, paco: all.includes(paco) ? paco : null};
    }

    _look(slowly) {
        const {all: bare} = this._bareOnes();
        const one = this.hasTheBar;
        if (one !== this._one) {
            // What isn't hidden any more has to come back first.
            this._show(false);
            this._one = one;
            // His window has no row of its own under it.
            this._settings.set_boolean('one-bar', one);
        }
        this._cover(bare);
        this._ways.look(this.on);
        const beside = one ? ['', ''] : this._besides(this.role('paco'));
        if (beside.join('\n') !== this._settings.get_strv('beside-him').join('\n'))
            this._settings.set_strv('beside-him', beside);
        const hide = bare.includes(manager().get_active_workspace()) && !overviewIsUp();
        if (hide)
            this._hide(slowly);
        else
            this._show(slowly);
    }

    _hide(slowly) {
        this._hidden = true;
        for (const piece of this._pieces()) {
            this._keepAway(piece);
            piece.remove_transition('opacity');
            piece.ease({
                opacity: 0,
                duration: slowly ? SLIDE : 0,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onComplete: () => this._hidden && piece.hide(),
            });
        }
    }

    // Others bring them back too: the overview, a film that ends, a screen that
    // comes. What counts is only which desktop is in sight.
    _keepAway(piece) {
        this._watched ??= new Set();
        if (this._watched.has(piece))
            return;
        this._watched.add(piece);
        piece.connectObject('notify::visible', () => {
            if (this._hidden && piece.visible)
                this._soon();
        }, 'destroy', () => this._watched.delete(piece), this);
    }

    _show(slowly) {
        if (!this._hidden)
            return;
        this._hidden = false;
        for (const piece of this._pieces(true)) {
            piece.remove_transition('opacity');
            // The top bar may be switched off for every desktop.
            if (piece !== Main.layoutManager.panelBox || !this._settings.get_boolean('hide-top-bar'))
                piece.show();
            piece.ease({
                opacity: 255,
                duration: slowly ? SLIDE : 0,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            });
        }
    }

    // The room that the two take is only taken where they are.
    _cover(bare) {
        let changed = this._covered !== this._one;
        this._covered = this._one;
        for (const [workspace] of this._bared) {
            if (bare.includes(workspace))
                continue;
            delete workspace.set_builtin_struts;
            this._bared.delete(workspace);
            changed = true;
        }
        for (const workspace of bare) {
            if (this._bared.has(workspace))
                continue;
            this._bared.set(workspace, true);
            workspace.set_builtin_struts = struts => {
                const taken = this._pieces().map(piece => {
                    const [x, y] = piece.get_transformed_position();
                    const [w, h] = piece.get_transformed_size();
                    return r => r.x <= x + 1 && r.y <= y + 1 &&
                        r.x + r.width >= x + w - 1 && r.y + r.height >= y + h - 1;
                });
                const left = struts.filter(strut => !taken.some(by => by(strut.rect)));
                Meta.Workspace.prototype.set_builtin_struts.call(workspace, left);
            };
            changed = true;
        }
        if (changed)
            Main.layoutManager._queueUpdateRegions();
    }
}
