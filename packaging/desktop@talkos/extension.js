// The TalkOS desktop: a bare screen, a small clock, and the Super key.
//
// GNOME gives a tap of Super to its own overview, and no setting can hand it
// to a program, so this small extension does. Everything it changes is put back
// in disable(). If TalkOS doesn't open, the usual overview does, so Super
// never does nothing.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GnomeDesktop from 'gi://GnomeDesktop';
import GObject from 'gi://GObject';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const PROGRAM = '/usr/bin/talkos-overlay';

// Open windows, for "switch to the browser". Titles go no further than the
// TalkOS service on this computer.
const INTERFACE = `
<node>
  <interface name="org.talkos.Desktop">
    <method name="Windows"><arg type="a(tss)" direction="out"/></method>
    <method name="Activate"><arg type="t" direction="in"/><arg type="b" direction="out"/></method>
    <method name="Close"><arg type="t" direction="in"/><arg type="b" direction="out"/></method>
  </interface>
</node>`;

export default class TalkosDesktop extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._startWithoutOverview();
        this._takeSuper();
        this._bareScreen();
        this._offerWindows();
    }

    disable() {
        this._settings.disconnectObject(this);
        global.display.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        this._super(false);
        this._topBar(true);
        this._clock?.destroy();
        this._clock = null;
        this._wallClock = null;
        this._bus?.unexport();
        this._bus = null;
        if (this._name)
            Gio.bus_unown_name(this._name);
        this._name = 0;
        this._settings = null;
    }

    // -- the Super key ----------------------------------------------------

    _takeSuper() {
        global.display.connectObject('overlay-key', () => {
            if (this._superIsOurs)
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

    _openTalkos() {
        if (Main.overview.visible) {
            Main.overview.hide();
            return;
        }
        try {
            const context = global.create_app_launch_context(0, -1);
            const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
            launcher.setenv('XDG_ACTIVATION_TOKEN',
                context.get_startup_notify_id(null, []) ?? '', true);
            const process = launcher.spawnv([PROGRAM]);
            process.wait_check_async(null, (_, result) => {
                try {
                    process.wait_check_finish(result);
                } catch (e) {
                    logError(e, 'TalkOS did not open');
                    Main.overview.show();
                }
            });
        } catch (e) {
            logError(e, 'TalkOS did not start');
            Main.overview.show();
        }
    }

    // -- the screen -------------------------------------------------------

    _startWithoutOverview() {
        if (!Main.layoutManager._startingUp)
            return;
        const had = Main.sessionMode.hasOverview;
        Main.sessionMode.hasOverview = false;
        Main.layoutManager._startInOverview = false;
        Main.layoutManager.connectObject('startup-complete', () => {
            Main.sessionMode.hasOverview = had;
        }, this);
    }

    _bareScreen() {
        const apply = () => {
            const hidden = this._settings.get_boolean('hide-top-bar');
            // The overview is the way back to the usual desktop, so it has
            // the bar with everything on it.
            this._topBar(!hidden || Main.overview.visible);
            this._cornerClock(this._settings.get_boolean('show-clock') && hidden &&
                !Main.overview.visible);
        };
        this._settings.connectObject(
            'changed::hide-top-bar', apply,
            'changed::show-clock', apply,
            'changed::clock-corner', () => this._placeClock(), this);
        Main.overview.connectObject('showing', apply, 'hidden', apply, this);
        Main.layoutManager.connectObject('monitors-changed', () => this._placeClock(), this);
        apply();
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
    }

    _cornerClock(shown) {
        if (!shown) {
            this._clock?.hide();
            return;
        }
        if (!this._clock) {
            // The same clock as the top bar's, with the same settings.
            this._wallClock = new GnomeDesktop.WallClock();
            this._clock = new St.Label({style_class: 'talkos-clock'});
            this._wallClock.bind_property('clock', this._clock, 'text',
                GObject.BindingFlags.SYNC_CREATE);
            // Behind the windows, like something on the wall.
            Main.layoutManager._backgroundGroup.add_child(this._clock);
            this._clock.connect('notify::width', () => this._placeClock());
        }
        this._clock.show();
        this._placeClock();
    }

    _placeClock() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!this._clock || !monitor)
            return;
        const corner = this._settings.get_string('clock-corner');
        const [, width] = this._clock.get_preferred_width(-1);
        const [, height] = this._clock.get_preferred_height(-1);
        this._clock.set_position(
            monitor.x + (corner.endsWith('left') ? 0 : monitor.width - width),
            monitor.y + (corner.startsWith('top') ? 0 : monitor.height - height));
    }

    // -- open windows -----------------------------------------------------

    _offerWindows() {
        this._bus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._bus.export(Gio.DBus.session, '/org/talkos/Desktop');
        this._name = Gio.bus_own_name(Gio.BusType.SESSION, 'org.talkos.Desktop',
            Gio.BusNameOwnerFlags.NONE, null, null, null);
    }

    _windows() {
        return global.display.list_all_windows()
            .filter(window => !window.is_skip_taskbar())
            .sort((a, b) => b.get_user_time() - a.get_user_time());
    }

    Windows() {
        const tracker = Shell.WindowTracker.get_default();
        return this._windows().map(window => [
            window.get_id(),
            tracker.get_window_app(window)?.get_name() ?? '',
            window.get_title() ?? '',
        ]);
    }

    Activate(id) {
        const window = this._windows().find(w => w.get_id() === id);
        if (window)
            Main.activateWindow(window);
        return !!window;
    }

    Close(id) {
        const window = this._windows().find(w => w.get_id() === id);
        window?.delete(global.get_current_time());
        return !!window;
    }
}
