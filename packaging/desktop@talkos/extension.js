// The TalkOS desktop: window control by asking, a Super key that opens TalkOS
// and, when wanted, no top bar and a small clock in a corner.
//
// GNOME lets no program move another's windows, and gives a tap of Super to
// its own overview, so this small extension does both. Everything it changes
// is put back in disable(). If TalkOS doesn't open, the usual overview does,
// so Super never does nothing.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GnomeDesktop from 'gi://GnomeDesktop';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import Pango from 'gi://Pango';
import St from 'gi://St';

import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

import {Arrivals} from './arrivals.js';
import {Arrow} from './arrow.js';
import {Desktops} from './desktops.js';
import {OwnDesktop} from './own.js';
import {Prompt, Taco} from './taco.js';
import {ScreenSize} from './size.js';

const SIGTERM = 15;
const PROGRAM = '/usr/bin/talkos-overlay';
// How the icons of the desktop say that they take a border from others.
const ICONS_TAKE_BORDERS = '130cbc66-235c-4bd6-8571-98d2d8bba5e2';
// One row or column of them.
const ICON_ROOM = 140;

// Open windows, for "switch to the browser" and "close the calculator". There
// is a fixed list of things to do with one, and no way to run anything else.
// Every call needs the key from a file that only this user can read, which
// keeps apps in a sandbox out.
const INTERFACE = `
<node>
  <interface name="org.talkos.Desktop">
    <method name="Windows">
      <arg type="s" name="key" direction="in"/>
      <arg type="a(tsss)" name="windows" direction="out"/>
    </method>
    <method name="State">
      <arg type="s" name="key" direction="in"/>
      <arg type="s" name="state" direction="out"/>
    </method>
    <method name="Act">
      <arg type="s" name="key" direction="in"/>
      <arg type="t" name="window" direction="in"/>
      <arg type="s" name="action" direction="in"/>
      <arg type="b" name="done" direction="out"/>
    </method>
    <method name="Place">
      <arg type="s" name="key" direction="in"/>
      <arg type="s" name="how" direction="in"/>
      <arg type="b" name="done" direction="out"/>
    </method>
    <property name="Pieces" type="b" access="read"/>
    <property name="MovesClock" type="b" access="read"/>
    <property name="KeepsShare" type="b" access="read"/>
    <method name="Workspace">
      <arg type="s" name="key" direction="in"/>
      <arg type="s" name="which" direction="in"/>
      <arg type="u" name="now" direction="out"/>
    </method>
    <method name="Desktops">
      <arg type="s" name="key" direction="in"/>
      <arg type="s" name="what" direction="in"/>
      <arg type="s" name="which" direction="in"/>
      <arg type="s" name="value" direction="in"/>
      <arg type="b" name="go" direction="in"/>
      <arg type="u" name="number" direction="out"/>
    </method>
    <method name="Send">
      <arg type="s" name="key" direction="in"/>
      <arg type="t" name="window" direction="in"/>
      <arg type="s" name="to" direction="in"/>
      <arg type="u" name="was" direction="out"/>
      <arg type="u" name="now" direction="out"/>
      <arg type="u" name="here" direction="out"/>
    </method>
    <method name="Spot">
      <arg type="s" name="key" direction="in"/>
      <arg type="s" name="where" direction="in"/>
      <arg type="i" name="x" direction="out"/>
      <arg type="i" name="y" direction="out"/>
      <arg type="s" name="there" direction="out"/>
      <arg type="b" name="seen" direction="out"/>
    </method>
    <method name="Size">
      <arg type="s" name="key" direction="in"/>
      <arg type="s" name="wish" direction="in"/>
      <arg type="s" name="asks" direction="in"/>
      <arg type="s" name="keep" direction="in"/>
      <arg type="s" name="back" direction="in"/>
      <arg type="u" name="now" direction="out"/>
      <arg type="u" name="was" direction="out"/>
      <arg type="s" name="resolution" direction="out"/>
      <arg type="s" name="other" direction="out"/>
    </method>
    <method name="KeepSize">
      <arg type="s" name="key" direction="in"/>
      <arg type="b" name="keep" direction="in"/>
      <arg type="u" name="now" direction="out"/>
      <arg type="u" name="was" direction="out"/>
      <arg type="s" name="resolution" direction="out"/>
      <arg type="s" name="before" direction="out"/>
    </method>
  </interface>
</node>`;

// Ubuntu's dock, which has no other way to be found.
const DOCK_NAME = 'dashtodockContainer';
// The list of apps chooses its own size of icons until it's told one.
const USUAL_ICONS = 96;
const NAME_LINE = 20;
const TIGHT = 8;
// What an icon on Ubuntu's desktop takes, with its name under it.
const ICON = {width: 120, height: 106, gap: 2};
const OUR_APP = 'talkos.desktop';
// What a file is dragged as, and more names than anyone drops.
const FILES = 'text/uri-list';
const MOST_NAMES = 200000;
// What a copied picture can be, the best first, and where it lies.
const PICTURES = ['image/png', 'image/jpeg', 'image/webp', 'image/bmp'];
const PASTED = 'talkos-pasted';
// Where the open window hears what it is wanted for.
const WINDOW = 'talkos-overlay.sock';
const DOCK_SCHEMA = 'org.gnome.shell.extensions.dash-to-dock';
const ACROSS = {top: 'BOTTOM', bottom: 'TOP', left: 'RIGHT', right: 'LEFT'};
const DOCK_MARKS = 'show-icons-emblems';

// Dropped this near to a side, by share of the screen, a window belongs to it.
const CLOSE = 0.02;
// The smallest TalkOS window there is, which is one line to type in, and how
// far a slim one opens to show an answer.
const LEAST_WIDE = 480;
// Between our window and the menu beside or above it.
const GAP = 8;
const ENOUGH = 420;
const LEAST_HIGH = 56;
const OPEN_SHARE = 0.6;

const KEY_FILE = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'talkos-desktop-key']);

// Says nothing to anyone when it is there already. Before the dock has its
// size, sums with it come to no number at all, and a clock placed there takes
// the whole screen with it.
function moveTo(actor, x, y) {
    if (!Number.isFinite(x) || !Number.isFinite(y))
        return;
    if (actor.x !== x || actor.y !== y)
        actor.set_position(x, y);
}

// Room at the sides of a page of apps, and not half of the screen.
function aside(padding) {
    const less = new Clutter.Margin();
    for (const side of ['top', 'right', 'bottom', 'left'])
        less[side] = Math.min(padding[side], 40);
    return less;
}

// For as long as the desktop runs, also when this is switched off and on.
let openedOnce = false;

export default class TalkosDesktop extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._desktops = new Desktops(this._settings, () => this._ours());
        this._startWithoutOverview();
        this._openAtTheStart();
        this._takeSuper();
        this._takeSuperTab();
        this._screen();
        this._offerWindows();
        this._placeOurs();
        this._dockMenu();
        this._appIcons();
        this._prompt = new Prompt({
            send: what => this._ask(what),
            says: (key, usual) =>
                Shell.AppSystem.get_default().lookup_app(OUR_APP)?.get_app_info()?.get_string(key) || usual,
        });
        this._taco = new Taco({
            icons: () => this._ourIcons(),
            seen: () => !!global.display.focus_window && isOurs(global.display.focus_window),
        });
        this._takeDrops();
        this._iconsClear();
        this._size = new ScreenSize(this._settings);
        this._arrivals = new Arrivals((window, desktop, how) => {
            const asked = this._desktops.at(desktop);
            const there = asked < 0 ? asked : this._own.placeFor(window, asked);
            if (there >= 0)
                window.change_workspace_by_index(there, false);
            // Bringing up what is elsewhere would take them along.
            if (window.get_workspace()?.active)
                Main.activateWindow(window);
            if (how === 'maximize')
                maximize(window);
            else if (how)
                halfOf(window, how);
        });
        this._arrow = new Arrow(this._settings, () => this._ours(), isBig, this._desktops);
        this._own = new OwnDesktop(this._settings, this._desktops, {
            ours: () => this._ours(),
            isOurs: window => isOurs(window) || isMenu(window),
            open: () => this._openTalkos(),
            openSettings: () => this._openSettings(),
            awaits: window => this._arrivals.awaits(window),
            maximize,
            // A window among the others again, where it stood as one.
            asWindow: window => {
                if (isMaximized(window))
                    unmaximize(window);
                this._applyPlace(window);
            },
        });
    }

    disable() {
        this._own.destroy();
        this._own = null;
        this._arrow.destroy();
        this._arrow = null;
        this._desktops.destroy(!Main.sessionMode.isLocked);
        this._desktops = null;
        this._size.destroy();
        this._size = null;
        this._arrivals.destroy();
        this._arrivals = null;
        settling.forEach(id => GLib.source_remove(id));
        settling.clear();
        this._tellIcons(null);
        this._appIcons(USUAL_ICONS);
        this._dragEnds();
        global.display.get_selection().disconnectObject(this);
        this._injected?.clear();
        this._injected = null;
        this._settings.disconnectObject(this);
        global.display.disconnectObject(this);
        for (const window of global.display.list_all_windows()) {
            window.disconnectObject(this);
            window.get_compositor_private()?.disconnectObject(this);
        }
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        Main.extensionManager.disconnectObject(this);
        this._super(false);
        this._superTab(false);
        this._topBar(true);
        Main.sessionMode.disconnectObject(this);
        Main.layoutManager.uiGroup.disconnectObject(this);
        this._dock?.disconnectObject(this);
        this._dock = null;
        this._banners?.disconnectObject(this);
        this._banners = null;
        if (this._waking)
            GLib.source_remove(this._waking);
        this._waking = 0;
        this._prompt.close();
        this._prompt = null;
        this._taco.destroy();
        this._taco = null;
        if (this._soon)
            GLib.source_remove(this._soon);
        this._soon = 0;
        if (this._settling)
            GLib.source_remove(this._settling);
        this._settling = 0;
        this._barClock('home');
        this._strip?.destroy();
        this._strip = null;
        this._clock?.destroy();
        this._clock = null;
        this._wallClock = null;
        this._bus?.unexport();
        this._bus = null;
        if (this._name)
            Gio.bus_unown_name(this._name);
        this._name = 0;
        GLib.unlink(KEY_FILE);
        this._key = null;
        this._places = null;
        this._settings = null;
    }

    // -- the Super key ----------------------------------------------------

    _takeSuper() {
        global.display.connectObject('overlay-key', () => {
            if (!this._superIsOurs)
                return;
            // The same key brings them back to where they were.
            if (this._own.on && (this._own.comes() || this._own.goesBack()))
                return;
            this._openTalkos();
        }, this);
        const apply = () => this._super(this._settings.get_boolean('super-key'));
        this._settings.connectObject('changed::super-key', apply, this);
        apply();
    }

    // Super with another key still does what it always did.
    _super(ours) {
        if (ours === !!this._superIsOurs)
            return;
        if (ours) {
            // Everything that listened before we did, which is the overview.
            this._blocked = GObject.signal_handler_find(global.display, {signalId: 'overlay-key'});
            if (this._blocked)
                GObject.signal_handler_block(global.display, this._blocked);
        } else if (this._blocked) {
            GObject.signal_handler_unblock(global.display, this._blocked);
            this._blocked = 0;
        }
        this._superIsOurs = ours;
    }

    // Super and Tab show all windows, the way they do on Windows. The switchers
    // stay loaded, for Alt and Tab and for whoever gave them other keys.
    _takeSuperTab() {
        const apply = () => this._superTab(this._settings.get_boolean('super-tab'));
        this._settings.connectObject('changed::super-tab', apply, this);
        apply();
    }

    _superTab(ours) {
        if (ours === !!this._superTabIsOurs)
            return;
        const usual = Main.wm._startSwitcher.bind(Main.wm);
        const withSuper = Clutter.ModifierType.MOD4_MASK | Clutter.ModifierType.SUPER_MASK;
        const handler = !ours ? usual : (display, window, event, binding) => {
            if (binding.get_mask() & withSuper)
                Main.overview.toggle();
            else if (!Main.overview.visible)
                usual(display, window, event, binding);
        };
        const modes = ours ? Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW
            : Shell.ActionMode.NORMAL;
        for (const name of ['switch-applications', 'switch-applications-backward'])
            Main.wm.setCustomKeybindingHandler(name, modes, handler);
        this._superTabIsOurs = ours;
    }

    // With `files`, addresses of what was dropped on us.
    _openTalkos(files = null) {
        // A window that is open and can't be typed in right now comes here.
        if (this._toFront() && !files)
            return;
        this._start(files ? ['--here', ...files] : []);
    }

    // The menu with everything that can be set, wherever someone is.
    _openSettings() {
        // The second press puts them away.
        const menu = global.display.list_all_windows().find(isMenu);
        if (menu) {
            menu.delete(global.get_current_time());
            return;
        }
        this._start(['--settings']);
    }

    _start(asked) {
        Main.overview.hide();
        try {
            const context = global.create_app_launch_context(0, -1);
            const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
            launcher.setenv('XDG_ACTIVATION_TOKEN',
                context.get_startup_notify_id(null, []) ?? '', true);
            const process = launcher.spawnv([PROGRAM, ...asked]);
            process.wait_check_async(null, (_, result) => {
                try {
                    process.wait_check_finish(result);
                } catch (e) {
                    // Closed from outside, like at the end of an update.
                    if (process.get_if_signaled() && process.get_term_sig() === SIGTERM)
                        return;
                    logError(e, 'TalkOS did not open');
                    Main.overview.show();
                }
            });
        } catch (e) {
            logError(e, 'TalkOS did not start');
            Main.overview.show();
        }
    }

    // The menu on our own icon in the dock. TalkOS belongs to the computer and
    // is there once, so of "All Windows", "New Window", "Unpin" and "Quit"
    // nothing is of use. What is left is "Restart", and to paste into the line
    // from whatever desktop someone is on. The dock builds its menu new each
    // time, right before it opens, and any other menu, or one that is built in
    // another way, stays as it is.
    _dockMenu() {
        this._injected = new InjectionManager();
        const paste = how => this._paste(how);
        this._injected.overrideMethod(PopupMenu.PopupMenu.prototype, 'open', original =>
            function (...args) {
                try {
                    ourMenu(this, paste);
                } catch (e) {
                    logError(e, 'the menu of TalkOS in the dock stays as it was');
                }
                return original.apply(this, args);
            });
    }

    // What was copied goes into the line of our window, which comes here for
    // it. Files count as if they were dropped. Only a press in the menu does
    // this, and it runs only when that is what was pressed. With 'prompt' it
    // waits in a line of its own over whatever is on the screen, and so do
    // files and pictures that are to run: by themselves they say nothing.
    _paste(how) {
        const clipboard = St.Clipboard.get_default();
        const kind = St.ClipboardType.CLIPBOARD;
        const kinds = clipboard.get_mimetypes(kind);
        const staysHere = how !== 'paste';
        const take = files => staysHere ? this._prompt.open({files}) : this._drop(files);
        if (kinds.includes(FILES)) {
            clipboard.get_content(kind, FILES, (_, bytes) => {
                const names = new TextDecoder().decode(bytes.get_data());
                take(names.split(/\r?\n/).filter(l => l && !l.startsWith('#')).slice(0, 500));
            });
            return;
        }
        clipboard.get_text(kind, (_, text) => {
            if (!text && this._pastePicture(take))
                return;
            if (how === 'prompt') {
                this._prompt.open({text: text ?? ''});
                return;
            }
            const picture = kinds.some(k => k.startsWith('image/'));
            const what = text ? how : picture ? 'a picture' : 'nothing';
            const words = [what, text ?? ''].join('\n');
            this._tellTalkos(words, () => {
                this._openTalkos();
                this._tellSoon(words, 50);
            });
            this._toFront();
        });
    }

    // Typed over whatever is on the screen: it goes to our window, wherever
    // that is, and whoever typed it stays here.
    _ask({files = [], text = '', words}) {
        const said = ['ask', files.length, ...files, words.replace(/\s+/g, ' '), text].join('\n');
        this._tellTalkos(said, () => {
            const here = global.workspace_manager.get_active_workspace();
            const window = global.display.focus_window;
            this._start([]);
            this._tellSoon(said, 100, () => {
                here.activate(global.get_current_time());
                if (window && !window.is_override_redirect() && window.get_workspace() === here)
                    window.activate(global.get_current_time());
                else
                    this._ours()?.minimize();
            });
        });
    }

    // A copied picture counts as if a file was dropped. It lies where nothing
    // is written to a disk and only its owner can read, the last few of them,
    // until they log out. False when none is copied.
    _pastePicture(take = files => this._drop(files)) {
        const clipboard = St.Clipboard.get_default();
        const kind = St.ClipboardType.CLIPBOARD;
        const type = PICTURES.find(k => clipboard.get_mimetypes(kind).includes(k));
        if (!type)
            return false;
        clipboard.get_content(kind, type, (_, bytes) => {
            if (!bytes?.get_size())
                return;
            const folder = GLib.build_filenamev([GLib.get_user_runtime_dir(), PASTED]);
            GLib.mkdir_with_parents(folder, 0o700);
            const kept = [];
            const all = Gio.File.new_for_path(folder)
                .enumerate_children('standard::name', Gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
            for (let one = all.next_file(null); one; one = all.next_file(null))
                kept.push(one.get_name());
            kept.sort();
            for (const old of kept.slice(0, -3))
                GLib.unlink(GLib.build_filenamev([folder, old]));
            const now = GLib.DateTime.new_now_local().format('%Y-%m-%d %H-%M-%S');
            const ending = type.split('/')[1];
            const file = Gio.File.new_for_path(
                GLib.build_filenamev([folder, `Pasted picture ${now}.${ending}`]));
            file.replace_contents_bytes_async(bytes, null, false,
                Gio.FileCreateFlags.PRIVATE, null, (to, wrote) => {
                    try {
                        to.replace_contents_finish(wrote);
                        take([to.get_uri()]);
                    } catch (e) {
                        logError(e, 'the copied picture was not pasted');
                    }
                });
        });
        return true;
    }

    // The window is on its way, and listens as soon as it is there.
    _tellSoon(words, tries, wasTold = () => {}) {
        GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, 200, () => {
            if (this._settings && tries > 0)
                this._tellTalkos(words, () => this._tellSoon(words, tries - 1, wasTold), wasTold);
        });
    }

    // Files that are let go over our icon in the dock, on any desktop, or over
    // our own window. Wayland tells only the window under the pointer about a
    // drag, and our icon is none, but the shell knows that one is going on. It
    // is the names that are taken, and only when they are dropped here.
    _takeDrops() {
        const selection = global.display.get_selection();
        const kind = Meta.SelectionType.SELECTION_DND;
        selection.connectObject('owner-changed', (_, type, source) => {
            if (type !== kind)
                return;
            if (!source) {
                const [x, y, held] = global.get_pointer();
                // Still held means that it was given up with Escape.
                const lets = this._drag && !(held & Clutter.ModifierType.BUTTON1_MASK);
                const ours = lets && this._isOverUs(x, y);
                const drag = this._dragEnds(ours);
                if (ours && this._iconAt(x, y) && !this._settings.get_boolean('drop-goes'))
                    this._prompt.open({files: drag.files});
                else if (ours)
                    this._drop(drag.files);
                return;
            }
            this._dragEnds();
            if (!selection.get_mimetypes(kind).includes(FILES))
                return;
            const now = {files: [], over: null, says: 'not over'};
            this._drag = now;
            const names = Gio.MemoryOutputStream.new_resizable();
            selection.transfer_async(kind, FILES, MOST_NAMES, names, null, (_from, result) => {
                try {
                    selection.transfer_finish(result);
                    names.close(null);
                    const said = new TextDecoder().decode(names.steal_as_bytes().get_data());
                    now.files = said.split(/\r?\n/).filter(l => l && !l.startsWith('#')).slice(0, 500);
                } catch {
                    // Let go before it said what it is.
                }
            });
            now.follow = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 60, () => {
                const [x, y] = global.get_pointer();
                const icon = this._iconAt(x, y);
                this._showsItTakes(now, icon);
                this._tellsTheWindow(now, !icon && this._isOverOurWindow(x, y));
                return GLib.SOURCE_CONTINUE;
            });
        }, this);
    }

    // What is let go here shows up in place of what was said about it, so the
    // window hears of it only once.
    _dragEnds(ours = false) {
        const drag = this._drag;
        this._drag = null;
        if (drag) {
            GLib.source_remove(drag.follow);
            this._showsItTakes(drag, null);
            if (!ours)
                this._tellsTheWindow(drag, false);
        }
        return drag;
    }

    // The window darkens under what is held over it, and names it.
    _tellsTheWindow(drag, over) {
        const says = over ? ['over', ...drag.files].join('\n') : 'not over';
        if (says !== drag.says)
            this._tellTalkos(says);
        drag.says = says;
    }

    // An open window gets it at once, and else a new one opens for it.
    _drop(files) {
        this._tellTalkos(['here', ...files].join('\n'), () => this._openTalkos(files));
        this._toFront();
    }

    // To the window that is open, by the same way that its program uses.
    _tellTalkos(words, isntThere = () => {}, wasTold = () => {}) {
        const place = GLib.build_filenamev([GLib.get_user_runtime_dir(), WINDOW]);
        const said = new TextEncoder().encode(words);
        const address = Gio.UnixSocketAddress.new(place);
        new Gio.SocketClient().connect_async(address, null, (client, result) => {
            let line;
            try {
                line = client.connect_finish(result);
            } catch {
                isntThere();
                return;
            }
            line.output_stream.write_bytes_async(said, GLib.PRIORITY_DEFAULT, null, (to, wrote) => {
                try {
                    to.write_bytes_finish(wrote);
                    wasTold();
                } catch (e) {
                    logError(e, 'TalkOS was not told');
                }
                line.close_async(GLib.PRIORITY_DEFAULT, null, null);
            });
        });
    }

    // The taco opens up a bit for what is held over it.
    _showsItTakes(drag, icon) {
        if (drag.over === icon)
            return;
        for (const [one, scale] of [[drag.over, 1], [icon, 1.25]]) {
            one?.set_pivot_point(0.5, 0.5);
            one?.ease({scale_x: scale, scale_y: scale, duration: 120});
        }
        icon?.connect('destroy', () => {
            drag.over = null;
        });
        drag.over = icon;
    }

    _isOverUs(x, y) {
        return !!this._iconAt(x, y) || this._isOverOurWindow(x, y);
    }

    _isOverOurWindow(x, y) {
        const here = global.workspace_manager.get_active_workspace();
        const shown = here.list_windows().filter(w => !w.minimized);
        const top = global.display.sort_windows_by_stacking(shown).reverse()
            .find(w => holds(w.get_frame_rect(), x, y));
        return !!top && isOurs(top);
    }

    // Our icon in the dock, or in each of them on several screens.
    _ourIcons() {
        return Main.layoutManager.uiGroup.get_children()
            .filter(dock => dock.get_name() === DOCK_NAME && dock.mapped)
            .map(dock => dock.dash?.getAppIcons?.().find(icon => icon.app?.get_id() === OUR_APP))
            .filter(icon => icon?.mapped);
    }

    _iconAt(x, y) {
        return this._ourIcons().find(ours => {
            const [left, top] = ours.get_transformed_position();
            const [width, height] = ours.get_transformed_size();
            return holds({x: left, y: top, width, height}, x, y);
        }) ?? null;
    }

    // -- the screen -------------------------------------------------------

    _startWithoutOverview() {
        if (!Main.layoutManager._startingUp || !this._settings.get_boolean('skip-overview'))
            return;
        const had = Main.sessionMode.hasOverview;
        Main.sessionMode.hasOverview = false;
        Main.layoutManager._startInOverview = false;
        Main.layoutManager.connectObject('startup-complete', () => {
            Main.sessionMode.hasOverview = had;
        }, this);
    }

    // Where the time and the settings are only in the TalkOS window, it is
    // there from the start.
    _openAtTheStart() {
        if (openedOnce)
            return;
        openedOnce = true;
        const open = () => {
            // He is on his desktop when they come there first.
            if (this._settings.get_string('own-desktop') === 'own') {
                this._openTalkos();
                return;
            }
            const nowhereElse = this._settings.get_boolean('hide-top-bar') &&
                !this._settings.get_boolean('show-clock');
            if (nowhereElse && this._settings.get_string('window-place') !== 'free')
                this._openTalkos();
        };
        // A slow computer gets here when the desktop is there already.
        if (Main.layoutManager._startingUp)
            Main.layoutManager.connectObject('startup-complete', open, this);
        else
            open();
    }

    // Each piece goes by its own setting, whatever the others are.
    _screen() {
        const apply = () => {
            const hidden = this._settings.get_boolean('hide-top-bar');
            // The overview keeps the bar, so nobody is ever without a way to
            // the network, the sound and the power button.
            this._topBar(!hidden || Main.overview.visible);
            this._clocks();
        };
        this._settings.connectObject(
            'changed::hide-top-bar', apply,
            'changed::show-clock', apply,
            'changed::move-clock', apply,
            'changed::clock-corner', apply, this);
        Main.overview.connectObject('showing', apply, 'hidden', apply, this);
        // The dock is made anew when it moves, and the places come a bit later.
        const soon = () => this._clocksSoon();
        Main.layoutManager.connectObject('monitors-changed', soon, 'startup-complete', soon, this);
        global.display.connectObject('workareas-changed', () => {
            this._placeClock();
            this._placeStrip();
        }, this);
        Main.sessionMode.connectObject('updated', soon, this);
        Main.layoutManager.uiGroup.connectObject('child-added', (_, child) => {
            if (child.get_name() === DOCK_NAME)
                soon();
        }, this);
        if (Gio.SettingsSchemaSource.get_default().lookup(DOCK_SCHEMA, true)) {
            this._dock = new Gio.Settings({schema_id: DOCK_SCHEMA});
            this._dock.connectObject('changed', soon, this);
            this._keepTheDockWhole();
            this._dockAcross();
        }
        soon();
        apply();
    }

    // The dock sits across from our window and goes along when that moves,
    // until someone gives it a side of its own, here or in the settings.
    _dockAcross() {
        const follow = () => {
            const across = ACROSS[this._settings.get_string('window-place')];
            if (across && this._settings.get_string('task-bar') === 'opposite' &&
                this._dock.get_string('dock-position') !== across)
                this._dock.set_string('dock-position', across);
        };
        const placed = () => {
            const across = ACROSS[this._settings.get_string('window-place')];
            if (across && this._settings.get_string('task-bar') === 'opposite' &&
                this._dock.get_string('dock-position') !== across)
                this._settings.set_string('task-bar', 'placed');
        };
        // From before this was a choice: a side that someone picked stays.
        if (this._settings.get_user_value('task-bar') === null &&
            this._dock.get_user_value('dock-position') !== null)
            placed();
        this._settings.connectObject(
            'changed::window-place', follow, 'changed::task-bar', follow, this);
        this._dock.connectObject('changed::dock-position', placed, this);
        follow();
    }

    // The icons of the desktop stay beside our window and not behind it, on
    // whatever side it is. Ubuntu's own icons take a border from others for
    // that, the way the dock gives them one, and nothing of theirs is changed.
    _iconsClear() {
        const tell = () => this._tellIcons(this._besideOurs());
        this._settings.connectObject(
            'changed::window-place', tell,
            'changed::height-share', tell,
            'changed::width-share', tell, this);
        global.display.connectObject('workareas-changed', tell, this);
        // They may start after us, or again.
        Main.extensionManager.connectObject('extension-state-changed', tell, this);
        tell();
    }

    // How far our window reaches in from each border, or nothing where that
    // would leave no room for an icon.
    _besideOurs() {
        const place = this._settings.get_string('window-place');
        const at = this._ours()?.get_monitor() ?? Main.layoutManager.primaryIndex;
        const monitor = Main.layoutManager.monitors[at];
        // The icons ask what is free on the first desktop, and that may be one
        // without a dock and a top bar.
        const usual = this._own?.on && monitor ? this._own.role('work') : null;
        if (usual) {
            const free = usual.get_work_area_for_monitor(at);
            return {[at]: {
                top: free.y - monitor.y,
                bottom: monitor.y + monitor.height - free.y - free.height,
                left: free.x - monitor.x,
                right: monitor.x + monitor.width - free.x - free.width,
            }};
        }
        const area = monitor && Main.layoutManager.getWorkAreaForMonitor(at);
        if (!area || place === 'free')
            return {};
        const wide = place === 'top' || place === 'bottom';
        const share = this._settings.get_double(wide ? 'height-share' : 'width-share');
        const takes = wide ? Math.max(LEAST_HIGH, Math.round(area.height * share))
            : Math.max(LEAST_WIDE, Math.round(area.width * share));
        if ((wide ? area.height : area.width) - takes < ICON_ROOM)
            return {};
        const margins = {
            top: area.y - monitor.y,
            bottom: monitor.y + monitor.height - area.y - area.height,
            left: area.x - monitor.x,
            right: monitor.x + monitor.width - area.x - area.width,
        };
        margins[place] += takes;
        return {[at]: margins};
    }

    _tellIcons(margins) {
        const told = JSON.stringify(margins);
        for (const uuid of Main.extensionManager.getUuids()) {
            const area = Main.extensionManager.lookup(uuid)?.stateObj?.DesktopIconsUsableArea;
            if (area?.uuid !== ICONS_TAKE_BORDERS || (area === this._toldIcons && told === this._told))
                continue;
            this._toldIcons = area;
            this._told = told;
            area.setMarginsForExtension(this.uuid, margins);
        }
    }

    // Ubuntu's dock loses its icons when notifications were off as it started
    // and are switched on later. It then asks for a part that it only makes
    // when the setting for the marks on its icons changes, so that is changed
    // and put back.
    _keepTheDockWhole() {
        if (!this._dock.settings_schema.has_key(DOCK_MARKS))
            return;
        this._banners = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
        let offSinceTheStart = !this._banners.get_boolean('show-banners');
        this._banners.connectObject('changed::show-banners', () => {
            if (!offSinceTheStart || !this._banners.get_boolean('show-banners'))
                return;
            offSinceTheStart = false;
            // After the dock has heard of it too.
            this._waking = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                this._waking = 0;
                if (this._dock.get_boolean(DOCK_MARKS)) {
                    const own = this._dock.get_user_value(DOCK_MARKS);
                    this._dock.set_boolean(DOCK_MARKS, false);
                    if (own)
                        this._dock.set_value(DOCK_MARKS, own);
                    else
                        this._dock.reset(DOCK_MARKS);
                }
                return GLib.SOURCE_REMOVE;
            });
        }, this);
    }

    _topBar(shown) {
        const box = Main.layoutManager.panelBox;
        if (shown === !this._barHidden)
            return;
        // Taken out of the layout, so windows get its space as well.
        Main.layoutManager.removeChrome(box);
        Main.layoutManager.addChrome(box, {affectsStruts: shown, trackFullscreen: shown});
        box.visible = shown;
        this._barHidden = !shown;
        this._placeClock();
    }

    // The dock slides in and settles, so it is looked at a few times.
    _clocksSoon() {
        this._looks = 5;
        this._dockReady = true;
        let patience = 60;
        this._soon ||= GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
            this._clocks();
            if (--this._looks > 0 || !this._dockReady && --patience > 0)
                return GLib.SOURCE_CONTINUE;
            this._soon = 0;
            return GLib.SOURCE_REMOVE;
        });
    }

    // One clock, wherever it was asked for: the top bar's own at the other end
    // of the bar or on a dock along the bottom, with its calendar. In a corner
    // where neither is, a small one on the wall.
    _clocks() {
        const shown = this._settings.get_boolean('show-clock');
        const corner = this._settings.get_string('clock-corner');
        const [row, side] = corner.split('-');
        let place = 'home';
        if (this._settings.get_boolean('move-clock')) {
            place = 'none';
            if (shown && row === 'top' && !this._settings.get_boolean('hide-top-bar'))
                place = side;
            else if (shown && row === 'bottom' && this._roomOnDock(side))
                place = 'dock';
        }
        this._barClock(place);
        this._cornerClock(shown && !Main.overview.visible && ['home', 'none'].includes(place));
    }

    _dockActor() {
        return Main.layoutManager.uiGroup.get_children().find(a => a.get_name() === DOCK_NAME);
    }

    // A dock that stays along the whole bottom, with its icons elsewhere.
    _roomOnDock(side) {
        const dock = this._dock;
        return !!dock && !!this._dockActor() &&
            dock.get_string('dock-position') === 'BOTTOM' &&
            dock.get_boolean('extend-height') && dock.get_boolean('dock-fixed') &&
            !dock.get_boolean('manualhide') &&
            (side === 'right' || dock.get_boolean('always-center-icons'));
    }

    // The clock of the top bar: 'home', 'left', 'right', 'dock' or 'none'.
    _barClock(place) {
        const clock = Main.panel.statusArea.dateMenu?.container;
        if (!clock || (place === 'home' && !this._clockAway))
            return;
        const into = {
            home: Main.panel._centerBox,
            left: Main.panel._leftBox,
            right: Main.panel._rightBox,
            none: Main.panel._centerBox,
        }[place];
        if (place === 'dock') {
            if (!this._strip) {
                this._strip = new St.Bin({style_class: 'talkos-dock-clock'});
                Main.layoutManager.addChrome(this._strip,
                    {affectsStruts: false, trackFullscreen: true});
                this._placeWhenItGrows(this._strip, () => this._placeStrip());
            }
            if (clock.get_parent() !== this._strip) {
                clock.get_parent()?.remove_child(clock);
                this._strip.set_child(clock);
            }
            this._placeStrip();
        } else {
            if (clock.get_parent() !== into) {
                clock.get_parent()?.remove_child(clock);
                into.insert_child_at_index(clock, place === 'right' ? -1 : 0);
            }
            if (this._strip) {
                Main.layoutManager.removeChrome(this._strip);
                this._strip.destroy();
                this._strip = null;
            }
        }
        clock.visible = place !== 'none';
        this._clockAway = place !== 'home';
    }

    // Moving something may say that its width changed, although it didn't. So
    // it is never moved from in there, or that would go on forever and freeze
    // the whole screen.
    _placeWhenItGrows(actor, place) {
        let width = -1;
        let soon = 0;
        actor.connect('notify::width', () => {
            const [, wanted] = actor.get_preferred_width(-1);
            if (wanted === width || soon)
                return;
            width = wanted;
            soon = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                soon = 0;
                place();
                return GLib.SOURCE_REMOVE;
            });
        });
        actor.connect('destroy', () => {
            if (soon)
                GLib.source_remove(soon);
        });
    }

    _placeStrip() {
        const dock = this._dockActor();
        const monitor = Main.layoutManager.primaryMonitor;
        if (!this._strip || !dock || !monitor)
            return;
        Main.layoutManager.uiGroup.set_child_above_sibling(this._strip, dock);
        const [, width] = this._strip.get_preferred_width(-1);
        const [, height] = this._strip.get_preferred_height(-1);
        const area = Main.layoutManager.getWorkAreaForMonitor(monitor.index);
        const top = area.y + area.height;
        const high = Math.max(monitor.y + monitor.height - top, height);
        let left = monitor.x, right = monitor.x + monitor.width;
        // Beside the button for all apps, at whichever end that is.
        const button = dock.dash?.showAppsButton;
        this._dockReady = true;
        if (button?.mapped) {
            const [x] = button.get_transformed_position();
            const [w] = button.get_transformed_size();
            this._dockReady = Number.isFinite(x) && Number.isFinite(w);
            if (!this._dockReady)
                return;
            if (x > monitor.x + monitor.width / 2)
                right = x;
            else
                left = x + w;
        }
        const atLeft = this._settings.get_string('clock-corner').endsWith('left');
        moveTo(this._strip,
            Math.round(atLeft ? left + 6 : right - width - 6),
            Math.round(monitor.y + monitor.height - high + (high - height) / 2));
    }

    _cornerClock(shown) {
        if (!shown) {
            this._clock?.hide();
            return;
        }
        if (!this._clock) {
            // The same clock as the top bar's, with the same settings.
            this._wallClock = new GnomeDesktop.WallClock();
            this._clock = new St.Button({
                style_class: 'talkos-clock',
                button_mask: St.ButtonMask.ONE | St.ButtonMask.THREE,
            });
            this._wallClock.bind_property('clock', this._clock, 'label',
                GObject.BindingFlags.SYNC_CREATE);
            // The same two as on the time in the bar.
            this._clock.connect('clicked', (_, which) => {
                if (this._own.opensCalendar(which === Clutter.BUTTON_SECONDARY))
                    this._calendarBeside(this._clock);
                else
                    this._openSettings();
            });
            // Behind the windows, like something on the wall.
            Main.layoutManager._backgroundGroup.add_child(this._clock);
            this._placeWhenItGrows(this._clock, () => this._placeClock());
        }
        this._clock.show();
        this._placeClock();
    }

    // GNOME's own calendar, which hangs on the top bar otherwise.
    _calendarBeside(beside) {
        const menu = Main.panel.statusArea.dateMenu?.menu;
        if (!menu)
            return;
        if (!this._barHidden || menu.isOpen) {
            menu.isOpen ? menu.close() : menu.open();
            return;
        }
        const home = menu.sourceActor;
        menu.sourceActor = beside;
        const done = menu.connect('open-state-changed', (_, open) => {
            if (open)
                return;
            menu.disconnect(done);
            menu.sourceActor = home;
        });
        menu.open();
    }

    _placeClock() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!this._clock || !monitor)
            return;
        const corner = this._settings.get_string('clock-corner');
        // Clear of the top bar and the dock.
        const area = Main.layoutManager.getWorkAreaForMonitor(monitor.index);
        const [, width] = this._clock.get_preferred_width(-1);
        const [, height] = this._clock.get_preferred_height(-1);
        moveTo(this._clock,
            area.x + (corner.endsWith('left') ? 0 : area.width - width),
            area.y + (corner.startsWith('top') ? 0 : area.height - height));
    }

    // -- open windows -----------------------------------------------------

    _offerWindows() {
        this._key = GLib.uuid_string_random();
        // Made with the right permissions from the start.
        GLib.file_set_contents_full(KEY_FILE, this._key,
            GLib.FileSetContentsFlags.CONSISTENT, 0o600);
        this._places = new Map();
        this._bus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._bus.export(Gio.DBus.session, '/org/talkos/Desktop');
        this._name = Gio.bus_own_name(Gio.BusType.SESSION, 'org.talkos.Desktop',
            Gio.BusNameOwnerFlags.NONE, null, null, null);
    }

    _windows() {
        return global.display.list_all_windows()
            .filter(window => !window.is_skip_taskbar() &&
                window.get_wm_class() !== 'talkos-overlay')
            .sort((a, b) => b.get_user_time() - a.get_user_time());
    }

    _check(key) {
        if (key !== this._key)
            throw new Error('This is for TalkOS only.');
    }

    // Tells this version from the one that had a single switch for all.
    get Pieces() {
        return true;
    }

    get MovesClock() {
        return true;
    }

    get KeepsShare() {
        return true;
    }

    // "next", "previous", "new", "here" or a number. What comes back is the
    // number of where we are, or 0 when there is no such one.
    Workspace(key, which) {
        this._check(key);
        const manager = global.workspace_manager;
        const at = manager.get_active_workspace_index();
        const last = manager.get_n_workspaces() - 1;
        const other = at > 0 ? at - 1 : at + 1;
        // Only asked about, nothing moves.
        if (which === 'here')
            return this._desktops.number(at);
        const to = {next: at + 1, previous: at - 1, other, new: last}[which] ??
            this._desktops.at(Number(which));
        if (!Number.isInteger(to) || to < 0 || to > last)
            return 0;
        // The same as a click on it in the overview: every window stays where
        // it is, ours too.
        manager.get_workspace_by_index(to).activate(global.get_current_time());
        return this._desktops.number(manager.get_active_workspace_index());
    }

    // Makes, names, closes and moves a desktop. No window closes by it.
    Desktops(key, what, which, value, go) {
        this._check(key);
        return this._desktops.change(what, which, value, go);
    }

    // A window to another workspace: a number, "here", "other", "next",
    // "previous" or "new", or "screen 2" for a monitor when there is one. What
    // comes back is the number of where it was, where it is and where we are,
    // and a monitor from 101. There is no such place when "now" is 0.
    Send(key, id, to) {
        this._check(key);
        const window = this._windows().find(w => w.get_id() === id);
        const manager = global.workspace_manager;
        const here = manager.get_active_workspace_index();
        const last = manager.get_n_workspaces() - 1;
        // Window 0 is the next one that opens: "2 left Files".
        if (id === 0) {
            const [, desktop, how, app] = to.match(/^(\d+) (left|right|maximize|-) ?(.*)$/) ?? [];
            if (!desktop)
                return [0, 0, this._desktops.number(here)];
            this._arrivals.expect(app, Number(desktop), how === '-' ? '' : how);
            return [0, Number(desktop), this._desktops.number(here)];
        }
        if (!window)
            return [0, 0, this._desktops.number(here)];
        const [first, number] = to.split(' ');
        const monitors = global.display.get_n_monitors();
        if (first === 'screen' && monitors > 1) {
            const was = window.get_monitor();
            const there = Number(number) - 1;
            if (there < 0 || there >= monitors)
                return [101 + was, 0, 101 + was];
            window.move_to_monitor(there);
            return [101 + was, 101 + there, 101 + was];
        }
        const was = window.get_workspace().index();
        // With two in use, "the other one" is the one it isn't on.
        const other = was !== here ? here : was > 0 ? was - 1 : was + 1;
        const called = Number(number ?? first);
        let there = {here, other, next: was + 1, previous: was - 1, new: last}[first] ??
            (called >= 1 && this._desktops.at(called) < 0 ? last : this._desktops.at(called));
        // There is always an empty one at the end, and that is as far as a new
        // number goes.
        if (!Number.isInteger(there) || there < 0)
            return [this._desktops.number(was), 0, this._desktops.number(here)];
        there = Math.min(there, last);
        // A browser stays where it is when it would go on Paco's own desktop.
        if (this._own.placeFor(window, there) !== there)
            there = was;
        const numbers = [was, there, here].map(at => this._desktops.number(at));
        window.change_workspace_by_index(there, false);
        if (there === here)
            Main.activateWindow(window);
        return numbers;
    }

    // Number, app, title, and "hidden", "elsewhere" for one on another desktop,
    // or "".
    Windows(key) {
        this._check(key);
        const tracker = Shell.WindowTracker.get_default();
        const here = global.workspace_manager.get_active_workspace();
        const away = window => window.located_on_workspace(here) ? '' : 'elsewhere';
        return this._windows().map(window => [
            window.get_id(),
            tracker.get_window_app(window)?.get_name() ?? '',
            window.get_title() ?? '',
            window.minimized ? 'hidden' : away(window),
        ]);
    }

    // All of it at once, for a question about it: the desktops and where we
    // are, the screens, and each window with the desktop that it's on.
    State(key) {
        this._check(key);
        const tracker = Shell.WindowTracker.get_default();
        const manager = global.workspace_manager;
        const here = manager.get_active_workspace_index();
        const windows = this._windows();
        const seen = w => !w.minimized && w.showing_on_its_workspace();
        const front = windows.find(w => seen(w) && w.get_workspace()?.index() === here);
        const spaces = this._desktops.list();
        return JSON.stringify({
            own: this._own.on,
            desktops: spaces.length,
            here: spaces[here].number,
            spaces,
            grows: Meta.prefs_get_dynamic_workspaces(),
            screens: Main.layoutManager.monitors.map(m => {
                const scale = global.display.get_monitor_scale(m.index);
                return [Math.round(m.width * scale), Math.round(m.height * scale)];
            }),
            windows: windows.map(w => ({
                app: tracker.get_window_app(w)?.get_name() ?? '',
                title: w.get_title() ?? '',
                desktop: spaces[w.get_workspace()?.index() ?? here].number,
                everywhere: w.is_on_all_workspaces(),
                hidden: w.minimized,
                front: w === front,
            })),
        });
    }

    Act(key, id, action) {
        this._check(key);
        const window = this._windows().find(w => w.get_id() === id);
        if (!window)
            return false;
        switch (action) {
        case 'show':
            Main.activateWindow(window);
            return true;
        case 'minimize':
            window.minimize();
            return true;
        case 'maximize':
            this._rememberPlace(window);
            maximize(window);
            Main.activateWindow(window);
            return true;
        case 'left':
        case 'right':
            this._rememberPlace(window);
            if (window.minimized)
                window.unminimize();
            Main.activateWindow(window);
            halfOf(window, action);
            return true;
        case 'back':
            return this._backInPlace(window);
        case 'close':
            // Asks the app, which may ask about unsaved work first.
            window.delete(global.get_current_time());
            return true;
        case 'force':
            window.kill();
            return true;
        default:
            return false;
        }
    }

    // -- TalkOS's own window ----------------------------------------------

    // On Wayland a program can't place its own window or see where it is, so
    // the place is kept and given back here.
    _placeOurs() {
        // Those that were open when the screen was locked are still here.
        global.display.list_all_windows().forEach(window => this._follow(window));
        global.display.connectObject('window-created', (_, window) => {
            const actor = window.get_compositor_private();
            actor?.connectObject('first-frame', () => {
                this._follow(window);
                if (!isOurs(window))
                    return;
                // A new window has no answer to show yet.
                this._open = false;
                this._applyPlace(window);
                // After a slow start the desktop doesn't know any more that it
                // was asked for, and leaves the keys with another window. That
                // is only right for someone who is typing there.
                const waits = global.backend.get_core_idle_monitor().get_idletime() > 700;
                if (waits && !window.has_focus())
                    this._nextTurn(() => Main.activateWindow(window), window);
            }, this);
        }, this);
        global.display.connectObject('grab-op-end', (_, window) => {
            if (window && isOurs(window) && !isMaximized(window))
                this._takeAsPut(window, CLOSE);
        }, this);
        // Changed by asking, or put back with "undo".
        const again = () => {
            const window = this._ours();
            if (window && !this._putting && !window.minimized && !window.fullscreen &&
                !isMaximized(window))
                this._applyPlace(window);
        };
        this._settings.connectObject(
            'changed::window-place', again,
            'changed::height-share', again,
            'changed::width-share', again, this);
        // The dock moved, came or went, or the screen changed. The window
        // shares what is left with everything else.
        global.display.connectObject('workareas-changed', () => {
            const window = this._ours();
            if (window && !window.minimized && !window.fullscreen && !isMaximized(window))
                this._stayClear(window);
        }, this);
        // A menu that took its time was still pressed for: it comes up, and
        // no message says that it is ready.
        global.display.connectObject('window-demands-attention', (_, window) => {
            if (isMenu(window))
                Main.activateWindow(window);
        }, this);
    }

    // Our window and its menu, for as long as they are open.
    _follow(window) {
        if (!isOurs(window) && !isMenu(window))
            return;
        const follow = () => {
            const menu = global.display.list_all_windows().find(isMenu);
            if (menu)
                this._placeMenu(menu);
        };
        window.connectObject('size-changed', follow, 'position-changed', follow, this);
        follow();
        if (!isOurs(window))
            return;
        window.connectObject('size-changed', () => {
            this._keepAtItsSideSoon(window);
            this._arrow?.update();
        }, 'notify::minimized', () => {
            this._arrow?.update();
            this._own?.look();
        }, 'workspace-changed', () => {
            // Another desktop may have more room, with no dock on it.
            if (this._own?.on && window.get_workspace())
                this._nextTurn(() => this._stayClear(window), window);
        }, 'raised', () => {
            // Whatever brings our window up leaves the open menu on top.
            global.display.list_all_windows().find(isMenu)?.raise();
        }, this);
    }

    // After the picture that is being drawn right now. What is on top must not
    // change while it is.
    _nextTurn(what, window) {
        const id = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            settling.delete(id);
            if (window.get_compositor_private())
                what();
            return GLib.SOURCE_REMOVE;
        });
        settling.add(id);
    }

    // From behind other windows, from another workspace or out of the
    // overview. False when there is no window, or it has the keys already.
    _toFront() {
        if (this._own?.on && this._own.role('paco'))
            return this._own.comes();
        const window = this._ours();
        if (!window || (window.has_focus() && !Main.overview.visible))
            return false;
        if (!window.is_on_all_workspaces())
            window.change_workspace(global.workspace_manager.get_active_workspace());
        Main.activateWindow(window);
        return true;
    }

    // The settings are a window of their own, right under the time, however slim
    // our window is. They go to the side with room and take all of it: empty
    // space on a short page is better than a long one that has to be scrolled.
    _placeMenu(menu) {
        const window = this._ours();
        if (!window)
            return;
        const area = window.get_work_area_current_monitor();
        const ours = window.get_frame_rect();
        const size = menu.get_frame_rect();
        const width = Math.min(size.width, area.width);
        let height = Math.min(size.height, area.height);
        // Where the time is, which only the window itself knows.
        const [across, down] = menu.get_title().split(' ').slice(-2).map(Number);
        const below = ours.y + down;
        const place = this._settings.get_string('window-place');
        // An icon's own small menu hangs under that icon.
        const small = menu.get_title().includes(' small ');
        if (!small)
            height = area.height - 2 * GAP;
        const beside = small ? -1 : place === 'left' ? ours.x + ours.width + GAP
            : place === 'right' ? ours.x - GAP - width : -1;
        let x = ours.x + across - width / 2;
        let y = below;
        if (beside >= area.x && beside + width <= area.x + area.width) {
            x = beside;
            y = ours.y + GAP;
        } else {
            const under = area.y + area.height - GAP - below;
            const above = ours.y - GAP - area.y;
            const up = height > under && above > under;
            // Less high, so that the time stays in sight, unless hardly
            // anything of it would be left.
            if (Math.max(under, above) >= ENOUGH)
                height = Math.min(height, up ? above : under);
            if (up)
                y = ours.y - GAP - height;
        }
        const to = inside(area, {x: Math.round(x), y: Math.round(y), width, height});
        if (window.above)
            menu.make_above();
        if (['x', 'y', 'width', 'height'].some(side => Math.abs(size[side] - to[side]) > 1))
            menu.move_resize_frame(false, to.x, to.y, to.width, to.height);
        if (!this._shown?.has(menu)) {
            this._shown = new WeakSet([menu]);
            Main.activateWindow(menu);
        }
    }

    // Big words need a higher line than was asked for. A window that keeps its
    // size when it gets a place isn't moved either, and at the bottom a higher
    // one would go below the screen. So look where it really is.
    _keepAtItsSide(window) {
        const place = this._settings.get_string('window-place');
        if (place === 'free' || global.display.is_grabbed?.() || window.minimized ||
            window.fullscreen || isMaximized(window))
            return;
        const area = window.get_work_area_current_monitor();
        const {x, y, width, height} = window.get_frame_rect();
        const across = place === 'right' ? area.x + area.width - width : area.x;
        const down = place === 'bottom' ? area.y + area.height - height : area.y;
        if (x !== across || y !== down)
            window.move_frame(true, across, down);
    }

    _keepAtItsSideSoon(window) {
        if (this._settling)
            GLib.source_remove(this._settling);
        this._settling = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 400, () => {
            this._settling = 0;
            if (this._ours() === window)
                this._keepAtItsSide(window);
            return GLib.SOURCE_REMOVE;
        });
    }

    _ours() {
        return global.display.list_all_windows().find(isOurs);
    }

    // Moved or resized by hand, so it is where the user wants it. Along a whole
    // side it belongs to that side and keeps the share of the screen that it
    // was given, also on another screen. Anywhere else it is loose.
    _takeAsPut(window, close) {
        const area = window.get_work_area_current_monitor();
        const {x, y, width, height} = window.get_frame_rect();
        const near = (a, b, size) => Math.abs(a - b) <= size * close;
        const wide = near(width, area.width, area.width) && near(x, area.x, area.width);
        const tall = near(height, area.height, area.height) && near(y, area.y, area.height);
        let place = 'free';
        if (this._own.on && wide && tall)
            place = 'whole';
        else if (wide && near(y, area.y, area.height))
            place = 'top';
        else if (wide && near(y + height, area.y + area.height, area.height))
            place = 'bottom';
        else if (tall && near(x, area.x, area.width))
            place = 'left';
        else if (tall && near(x + width, area.x + area.width, area.width))
            place = 'right';
        this._putting = true;
        if (place === 'top' || place === 'bottom')
            this._settings.set_double('height-share', shareOf(height, area.height));
        else if (place !== 'free')
            this._settings.set_double('width-share', shareOf(width, area.width));
        else
            this._keepRect(window);
        this._settings.set_string('window-place', place);
        this._putting = false;
        this._open = false;
        if (place !== 'free')
            this._applyPlace(window);
        return place;
    }

    _keepRect(window) {
        const {x, y, width, height} = window.get_frame_rect();
        this._settings.set_value('window-rect',
            new GLib.Variant('(iiii)', [x, y, width, height]));
    }

    _stayClear(window) {
        if (this._settings.get_string('window-place') !== 'free') {
            this._applyPlace(window);
            return;
        }
        const area = window.get_work_area_current_monitor();
        const now = window.get_frame_rect();
        const to = inside(area, now);
        if (to.x !== now.x || to.y !== now.y ||
            to.width !== now.width || to.height !== now.height)
            window.move_resize_frame(false, to.x, to.y, to.width, to.height);
    }

    _applyPlace(window) {
        if (this._settings.get_boolean('window-above'))
            window.make_above();
        else
            window.unmake_above();
        if (this._settings.get_boolean('window-everywhere'))
            window.stick();
        else
            window.unstick();
        // It is over everything until someone wants it back.
        if (isBig(window))
            return;
        const area = window.get_work_area_current_monitor();
        let place = this._settings.get_string('window-place');
        // Up to 0.5 the window was only ever loose or half the screen. One that
        // someone stretched along the top belongs there now.
        if (place === 'free' && this._settings.get_user_value('height-share') === null) {
            const [x, y, width, height] = this._settings.get_value('window-rect').deepUnpack();
            const along = width > area.width * 0.95 && x < area.x + area.width * 0.05 &&
                y < area.y + area.height * 0.06;
            if (along)
                place = 'top';
            this._settings.set_double('height-share', along
                ? shareOf(height, area.height)
                : this._settings.get_double('height-share'));
            this._settings.set_string('window-place', place);
        }
        if (place === 'free') {
            const [x, y, width, height] = this._settings.get_value('window-rect').deepUnpack();
            if (width >= 100 && height >= 40) {
                // A screen may be smaller now, or gone.
                const to = inside(area, {x, y, width, height});
                window.move_resize_frame(true, to.x, to.y, to.width, to.height);
                return;
            }
            // Loose, but nobody knows where: then where it usually is, and not
            // a thin line in the middle of the screen.
            place = 'top';
        }
        // On a desktop of his own he has all of it.
        if (place === 'whole') {
            window.move_resize_frame(true, area.x, area.y, area.width, area.height);
            return;
        }
        // A share of what the dock and the top bar leave free.
        const wide = place === 'top' || place === 'bottom';
        const share = this._settings.get_double(wide ? 'height-share' : 'width-share');
        const width = wide ? area.width : Math.max(LEAST_WIDE, Math.round(area.width * share));
        let height = wide ? Math.max(LEAST_HIGH, Math.round(area.height * share)) : area.height;
        // A slim one opens for an answer, and only for as long as that is read.
        if (wide && this._open)
            height = Math.max(height, Math.round(area.height * OPEN_SHARE));
        window.move_resize_frame(true,
            place === 'right' ? area.x + area.width - width : area.x,
            place === 'bottom' ? area.y + area.height - height : area.y,
            width, height);
        this._keepAtItsSideSoon(window);
    }

    // A side, "free", "middle", "bigger", "smaller", "slim", "usual", a number
    // of percent, "open" and "settle" for a slim one, "whole", "full" and
    // "as-it-was" for all of the screen, "is-big" to ask whether it has that,
    // "double" for a double click on its top, "away", "down", "above", "not-above" or
    // "front", or "overview" for all windows at once.
    Place(key, how) {
        this._check(key);
        const window = this._ours();
        if (how === 'front')
            return this._toFront();
        // They were asked for from the bar, or by their own icon. Whatever
        // comes in front after them would close them.
        if (how === 'settings') {
            const menu = global.display.list_all_windows().find(isMenu);
            if (menu && !menu.has_focus())
                Main.activateWindow(menu);
            return !!menu || this._own.hasTheBar || this._toFront();
        }
        // Something that was picked there moved a window, and that took the
        // keys. False when the menu isn't there any more.
        if (how === 'menu') {
            const menu = global.display.list_all_windows().find(isMenu);
            if (menu && !menu.has_focus())
                Main.activateWindow(menu);
            return !!menu;
        }
        // How far he is with what he was asked, for whoever is elsewhere.
        if (how.startsWith('taco-')) {
            this._taco.is(how.slice('taco-'.length));
            return true;
        }
        // Something was pasted in his window, and it isn't text.
        if (how === 'picture')
            return this._pastePicture();
        if (how === 'calendar') {
            const {menu} = Main.panel.statusArea.dateMenu ?? {};
            if (menu && !Main.panel.visible && this._clock?.visible) {
                this._calendarBeside(this._clock);
                return true;
            }
            if (!menu || !Main.panel.visible)
                return false;
            menu.open();
            return true;
        }
        if (how === 'overview') {
            Main.overview.show();
            return true;
        }
        // Only asked.
        if (how === 'is-big')
            return !!window && isBig(window);
        if (how === 'double')
            how = this._doubleClick(window);
        // The desktops beside his, by the arrows in his window.
        if (how === 'to-the-left' || how === 'to-the-right')
            return this._own.aside(how === 'to-the-right');
        // The key that brought him, pressed once more. With a desktop of his
        // own he stays there, and they go back to where they were.
        if (how === 'back')
            return this._own.on && !!this._ours() && (this._own.goesBack() || true);
        if (how === 'away' && this._own.on)
            return this._own.goesBack();
        if (how === 'away' || how === 'down') {
            window?.minimize();
            return !!window;
        }
        if (how === 'nothing')
            return true;
        const fills = how === 'full' || how === 'whole' && !this._own.on;
        if (fills) {
            if (!window)
                return false;
            if (how === 'full')
                window.make_fullscreen();
            else
                maximize(window);
            Main.activateWindow(window);
            return true;
        }
        // A place or a size is something for a window, and so he is one then.
        if (this._own.on && (Number(how) < 100 || ['left', 'right', 'top', 'bottom', 'middle',
            'free', 'slim', 'usual', 'smaller', 'above', 'everywhere'].includes(how)))
            this._settings.set_string('own-desktop', 'window');
        const stays = ['above', 'not-above', 'everywhere', 'not-everywhere', 'open', 'settle'];
        if (window && !stays.includes(how)) {
            if (window.fullscreen)
                window.unmake_fullscreen();
            if (isMaximized(window))
                unmaximize(window);
        }
        if (how === 'as-it-was') {
            if (window)
                this._applyPlace(window);
            return !!window;
        }
        if (how === 'above' || how === 'not-above') {
            this._settings.set_boolean('window-above', how === 'above');
        } else if (how === 'everywhere' || how === 'not-everywhere') {
            this._settings.set_boolean('window-everywhere', how === 'everywhere');
        } else if (how === 'open' || how === 'settle') {
            // Not a change of the place, so nothing is written down.
            this._open = how === 'open';
            if (!window || !['top', 'bottom'].includes(this._settings.get_string('window-place')))
                return false;
        } else if (this._settings.get_string('window-place') === 'whole' &&
            ['bigger', 'smaller', 'slim', 'usual'].includes(how)) {
            // All of a desktop has no side yet to be smaller at.
            if (how === 'smaller' || how === 'slim') {
                this._settings.set_double('height-share', how === 'slim' ? 0 : 0.8);
                this._settings.set_string('window-place', 'top');
            }
        } else if (['bigger', 'smaller', 'slim', 'usual'].includes(how) &&
            this._settings.get_string('window-place') !== 'free') {
            const place = this._settings.get_string('window-place');
            const key = place === 'top' || place === 'bottom' ? 'height-share' : 'width-share';
            const now = this._settings.get_double(key);
            this._open = false;
            if (how === 'usual')
                this._settings.reset(key);
            else
                this._settings.set_double(key, how === 'slim' ? 0
                    : Math.min(1, Math.max(0, now + (how === 'bigger' ? 0.15 : -0.15))));
        } else if (Number(how) >= 0 && Number(how) <= 100) {
            // So many percent of the screen.
            if (['free', 'whole'].includes(this._settings.get_string('window-place')))
                this._settings.set_string('window-place', 'top');
            const place = this._settings.get_string('window-place');
            this._open = false;
            this._settings.set_double(
                place === 'top' || place === 'bottom' ? 'height-share' : 'width-share',
                Number(how) / 100);
        } else if (['bigger', 'smaller', 'middle'].includes(how)) {
            if (!window)
                return false;
            const area = window.get_work_area_current_monitor();
            const now = window.get_frame_rect();
            const by = {bigger: 1.25, smaller: 0.8, middle: 1}[how];
            const width = Math.min(area.width, Math.max(480, Math.round(now.width * by)));
            const height = Math.min(area.height, Math.max(320, Math.round(now.height * by)));
            // Around its own middle, or the screen's.
            const x = how === 'middle' ? area.x + (area.width - width) / 2
                : now.x + (now.width - width) / 2;
            const y = how === 'middle' ? area.y + (area.height - height) / 2
                : now.y + (now.height - height) / 2;
            this._settings.set_string('window-place', 'free');
            this._settings.set_value('window-rect', new GLib.Variant('(iiii)',
                [Math.round(x), Math.round(y), width, height]));
        } else if (['free', 'top', 'bottom', 'left', 'right', 'whole'].includes(how)) {
            if (window && this._settings.get_string('window-place') === 'free')
                this._keepRect(window);
            this._settings.set_string('window-place', how);
        } else {
            return false;
        }
        if (window)
            this._applyPlace(window);
        return true;
    }

    // The icons in the list of apps, in the size that was asked for. Smaller
    // ones fit more on a page, and their names get a second line instead of
    // being cut off.
    _appIcons(always) {
        const size = () => always ?? this._settings.get_int('apps-icon-size');
        const grid = Main.overview._overview?._controls?._appDisplay?._grid;
        const layout = grid?.layout_manager;
        if (!layout)
            return;
        const dress = () => {
            const own = size() !== USUAL_ICONS;
            for (const item of grid.get_children()) {
                const text = item.icon?.label?.clutter_text;
                if (!text || !own && !item._talkosNames)
                    continue;
                item._talkosNames = own;
                const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
                // The icon, two lines for the name and what is between them.
                const side = Math.round(size() / scale + 2.2 * NAME_LINE);
                item.set_style(own ? `min-width: ${side}px; min-height: ${side}px;` : null);
                // One line or two, the icons stand in a row.
                item.icon.set({y_expand: own, y_align: own ? Clutter.ActorAlign.START : Clutter.ActorAlign.FILL});
                text.set({
                    line_wrap: own,
                    line_wrap_mode: own ? Pango.WrapMode.WORD_CHAR : Pango.WrapMode.NONE,
                    ellipsize: Pango.EllipsizeMode.END,
                });
            }
        };
        // The theme says how far apart they are, and says it again now and then.
        const space = () => {
            if (size() !== USUAL_ICONS)
                layout.set({column_spacing: TIGHT, row_spacing: TIGHT, page_padding: aside(layout.page_padding)});
        };
        const apply = () => {
            const own = size() !== USUAL_ICONS;
            grid.style_changed();
            dress();
            layout.fixed_icon_size = own ? size() : -1;
            space();
            // It only counts again when a page has another size.
            layout._childrenMaxSize = -1;
            // Right after signing in no page has a size yet. Counting then
            // gives room for no icon at all, and some would get lost.
            if (layout._pageWidth > 0 && layout._pageHeight > 1) {
                layout.adaptToSize(layout._pageWidth, layout._pageHeight - 1);
                layout.adaptToSize(layout._pageWidth, layout._pageHeight + 1);
            }
            grid.queue_relayout();
        };
        grid.disconnectObject(this);
        if (always === undefined) {
            this._settings.connectObject('changed::apps-icon-size', apply, this);
            grid.connectObject('child-added', dress, this);
            grid.connectObject('style-changed', space, this);
        }
        if (always === undefined ? size() !== USUAL_ICONS : grid.get_children().some(i => i._talkosNames))
            apply();
    }

    // Room for an icon on the desktop: at a side or in a corner, like "right"
    // or "bottom left", or anywhere. It has to be in sight, so it isn't under
    // our own window or the dock when that can be helped. Says where it is, and
    // whether it can be seen there.
    Spot(key, where) {
        this._check(key);
        const area = Main.layoutManager.getWorkAreaForMonitor(Main.layoutManager.primaryIndex);
        const covered = [];
        const window = this._ours();
        if (window && !window.minimized) {
            const {x, y, width, height} = window.get_frame_rect();
            const place = this._settings.get_string('window-place');
            // A slim one opens for every answer.
            const most = Math.max(height, Math.round(area.height * OPEN_SHARE));
            covered.push(place === 'top' ? {x, y, width, height: most}
                : place === 'bottom' ? {x, y: y + height - most, width, height: most}
                    : {x, y, width, height});
        }
        const dock = this._dockActor()?._slider ?? this._dockActor();
        if (dock?.visible) {
            const [x, y] = dock.get_transformed_position();
            const [width, height] = dock.get_transformed_size();
            // A dock along a side is an actor as long as that side, and only
            // what is drawn of it covers anything.
            if ([x, y, width, height].every(Number.isFinite) && width * height < area.width * area.height / 4)
                covered.push({x, y, width, height});
        }
        const free = (x, y) => !covered.some(c => x < c.x + c.width && x + ICON.width > c.x &&
            y < c.y + c.height && y + ICON.height > c.y);
        const wish = where.split(' ');
        const third = (at, size, names) => names[Math.min(2, Math.floor(3 * at / size))];
        const spots = [];
        const columns = Math.max(1, Math.floor(area.width / ICON.width));
        const rows = Math.max(1, Math.floor(area.height / ICON.height));
        for (let column = 0; column < columns; column++) {
            for (let row = 0; row < rows; row++) {
                const x = area.x + Math.round((column + 0.5) * area.width / columns);
                const y = area.y + Math.round((row + 0.5) * area.height / rows);
                const across = third(x - area.x, area.width, ['left', 'middle', 'right']);
                const down = third(y - area.y, area.height, ['top', 'middle', 'bottom']);
                const there = `${down} ${across}`;
                if (['left', 'right'].some(w => wish.includes(w) && across !== w) ||
                    ['top', 'bottom'].some(w => wish.includes(w) && down !== w) ||
                    where === 'middle' && there !== 'middle middle')
                    continue;
                // From the edge that was named. On the right at the top is where
                // an icon is least in the way.
                const from = wish.includes('left') ? column : columns - 1 - column;
                const off = wish.includes('bottom') ? rows - 1 - row : row;
                const far = where === 'middle'
                    ? Math.hypot(2 * column - columns + 1, 2 * row - rows + 1)
                    : from * rows + off;
                const seen = free(x - ICON.width / 2, y - ICON.height / 2);
                spots.push({x, y, there, seen, far: seen ? far : far + 1e6});
            }
        }
        const best = spots.sort((a, b) => a.far - b.far)[0];
        if (!best)
            return [area.x, area.y, 'top left', false];
        return [best.x - ICON.width / 2 + ICON.gap, best.y - ICON.height / 2 + ICON.gap,
            best.there, best.seen].map(it => typeof it === 'number' ? Math.round(it) : it);
    }

    // "bigger", "smaller" or a percentage. The numbers that come back are how
    // big everything is now and how big it was. A new size is only tried, and
    // goes back by itself unless someone keeps it.
    SizeAsync([key, wish, asks, keep, back], invocation) {
        this._aboutSize(key, invocation, size => size.change(wish, {asks, keep, back}));
    }

    // The answer to that, from the window. It counts too when the size has
    // gone back meanwhile.
    KeepSizeAsync([key, keep], invocation) {
        this._aboutSize(key, invocation, size => size.answer(keep));
    }

    _aboutSize(key, invocation, what) {
        try {
            this._check(key);
        } catch (e) {
            invocation.return_dbus_error('org.talkos.Error', e.message);
            return;
        }
        what(this._size).then(
            said => invocation.return_value(new GLib.Variant('(uuss)', said)),
            e => {
                logError(e, 'the screen size did not change');
                invocation.return_dbus_error('org.talkos.Error', e.message);
            });
    }

    // What the desktop does for a double click on the top of any window.
    _doubleClick(window) {
        const wish = new Gio.Settings({schema_id: 'org.gnome.desktop.wm.preferences'})
            .get_string('action-double-click-titlebar');
        if (wish === 'minimize')
            return 'away';
        if (!wish.startsWith('toggle-maximize'))
            return 'nothing';
        return window && isBig(window) ? 'as-it-was' : 'whole';
    }

    _rememberPlace(window) {
        const {x, y, width, height} = window.get_frame_rect();
        this._places.set(window.get_id(), {x, y, width, height, full: isMaximized(window)});
    }

    _backInPlace(window) {
        const was = this._places.get(window.get_id());
        const big = isBig(window);
        if (window.fullscreen)
            window.unmake_fullscreen();
        if (!was) {
            if (isMaximized(window))
                unmaximize(window);
            return big;
        }
        this._places.delete(window.get_id());
        if (was.full) {
            maximize(window);
        } else {
            unmaximize(window);
            window.move_resize_frame(true, was.x, was.y, was.width, was.height);
        }
        return true;
    }
}

function ourMenu(menu, paste) {
    const app = menu.sourceActor?.app;
    if (app?.get_id?.() !== OUR_APP || typeof menu._rebuildMenu !== 'function')
        return;
    const info = app.get_app_info();
    if (!info?.list_actions().includes('restart'))
        return;
    menu.removeAll();
    const name = (key, usual) => info.get_string(key) || usual;
    menu.addAction(name('X-TalkOS-PasteAndPrompt', 'Paste and prompt'), () => paste('prompt'));
    menu.addAction(name('X-TalkOS-PasteAndRun', 'Paste and run'), () => paste('run'));
    menu.addAction(name('X-TalkOS-Paste', 'Paste'), () => paste('paste'));
    menu.addAction(info.get_action_name('restart'), () => {
        info.launch_action('restart', global.create_app_launch_context(0, -1));
    });
}

function inside(area, {x, y, width, height}) {
    const w = Math.min(width, area.width);
    const h = Math.min(height, area.height);
    return {
        x: Math.min(Math.max(x, area.x), area.x + area.width - w),
        y: Math.min(Math.max(y, area.y), area.y + area.height - h),
        width: w,
        height: h,
    };
}

function holds(area, x, y) {
    return x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height;
}

function shareOf(size, whole) {
    return Math.min(1, Math.max(0, Math.round(size / whole * 1000) / 1000));
}

function isOurs(window) {
    return window.get_wm_class() === 'talkos-overlay' && !isMenu(window);
}

function isMenu(window) {
    return window.get_wm_class() === 'talkos-overlay' &&
        (window.get_title() ?? '').startsWith('TalkOS menu');
}

// GNOME 49 changed how these are called.

function isMaximized(window) {
    return window.is_maximized?.() ?? window.get_maximized() === Meta.MaximizeFlags.BOTH;
}

function isBig(window) {
    return window.fullscreen || isMaximized(window);
}

function maximize(window) {
    if (window.set_maximize_flags)
        window.maximize();
    else
        window.maximize(Meta.MaximizeFlags.BOTH);
}

function unmaximize(window) {
    if (window.set_unmaximize_flags)
        window.unmaximize();
    else
        window.unmaximize(Meta.MaximizeFlags.BOTH);
}

// An app that was full screen answers with its new size in its own time, and
// the place it was given can get lost with that. So it is looked at again.
const settling = new Set();

function halfOf(window, side) {
    const area = window.get_work_area_current_monitor();
    const width = Math.floor(area.width / 2);
    const x = side === 'left' ? area.x : area.x + area.width - width;
    const put = () => window.move_resize_frame(true, x, area.y, width, area.height);
    unmaximize(window);
    put();
    let looks = 10;
    const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
        // Whoever pulls at it by now wants it somewhere else.
        const held = global.display.is_grabbed?.() ?? false;
        const again = window.get_compositor_private() && !held && --looks > 0;
        if (!again) {
            settling.delete(id);
            return GLib.SOURCE_REMOVE;
        }
        if (window.get_frame_rect().x !== x)
            put();
        return GLib.SOURCE_CONTINUE;
    });
    settling.add(id);
}
