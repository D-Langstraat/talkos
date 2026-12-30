// The taco in the dock, for whoever is somewhere else and wants to stay there:
// a line over whatever is on the screen, with what was copied or let go on the
// taco beside it, and a mark on the taco that says how far he is with it.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Pango from 'gi://Pango';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const PICTURE = 56;
const LINE = 560;

const isPicture = type => type.startsWith('image/');

export class Prompt {
    // `send` gets the files, the text and the words, and `says` the texts of
    // the application in the language of the person.
    constructor({send, says}) {
        Object.assign(this, {_send: send, _says: says});
    }

    open({files = [], text = ''}) {
        this.close();
        this._what = {files, text};
        const some = files.length > 0 || text.trim() !== '';
        const line = new St.BoxLayout({style_class: 'talkos-prompt', reactive: true});
        if (some)
            line.add_child(files.length ? this._files(files) : this._quote(text));
        const hint = some ? this._says('X-TalkOS-Prompt', 'What should Paco do with it?')
            : this._says('X-TalkOS-JustAsk', 'What should Paco do?');
        this._entry = new St.Entry({
            style_class: 'talkos-prompt-entry',
            hint_text: hint,
            accessible_name: hint,
            can_focus: true,
            x_expand: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        line.add_child(this._entry);
        // Everything beside the line is a way out of it.
        this._layer = new St.Widget({reactive: true, layout_manager: new Clutter.FixedLayout()});
        this._layer.add_child(line);
        this._layer.connect('button-press-event', (_, event) => {
            if (!line.contains(global.stage.get_event_actor(event)))
                this.close();
            return Clutter.EVENT_PROPAGATE;
        });
        this._layer.connect('key-press-event', (_, event) => {
            if (event.get_key_symbol() !== Clutter.KEY_Escape)
                return Clutter.EVENT_PROPAGATE;
            this.close();
            return Clutter.EVENT_STOP;
        });
        this._entry.clutter_text.connect('activate', () => this._enter());
        Main.layoutManager.uiGroup.add_child(this._layer);
        const monitor = Main.layoutManager.primaryMonitor;
        const area = Main.layoutManager.getWorkAreaForMonitor(monitor.index);
        this._layer.set_position(monitor.x, monitor.y);
        this._layer.set_size(monitor.width, monitor.height);
        line.width = Math.min(LINE * St.ThemeContext.get_for_stage(global.stage).scale_factor,
            area.width - 40);
        const [, high] = line.get_preferred_height(line.width);
        line.set_position(
            Math.round(area.x - monitor.x + (area.width - line.width) / 2),
            Math.round(area.y - monitor.y + area.height - high - 24));
        // Since GNOME 50 a grab never fails, and there is nothing to ask it.
        // Whatever goes wrong here, the line never stays without the keys.
        try {
            this._grab = Main.pushModal(this._layer);
            if (this._grab.get_seat_state?.() === Clutter.GrabState?.NONE && Clutter.GrabState) {
                this.close();
                return;
            }
            this._entry.grab_key_focus();
        } catch (e) {
            logError(e, 'the line over the screen did not open');
            this.close();
        }
    }

    // Small, and as it is.
    _files(files) {
        const [first] = files.map(one => Gio.File.new_for_uri(one));
        const name = first.get_basename() ?? '';
        const [type] = Gio.content_type_guess(name, null);
        if (files.length === 1 && isPicture(type) && first.is_native()) {
            return new St.Icon({
                gicon: new Gio.FileIcon({file: first}),
                icon_size: PICTURE,
                accessible_name: name,
            });
        }
        const box = new St.BoxLayout({style_class: 'talkos-prompt-files'});
        box.add_child(new St.Icon({
            gicon: isPicture(type) && first.is_native() ? new Gio.FileIcon({file: first})
                : Gio.content_type_get_icon(type),
            icon_size: 32,
        }));
        box.add_child(this._small(files.length > 1 ? `${name}  +${files.length - 1}` : name));
        return box;
    }

    _quote(text) {
        return this._small(text.trim().replace(/\s+/g, ' ').slice(0, 200));
    }

    _small(text) {
        const label = new St.Label({
            style_class: 'talkos-prompt-what', text, y_align: Clutter.ActorAlign.CENTER});
        label.clutter_text.ellipsize = Pango.EllipsizeMode.END;
        return label;
    }

    _enter() {
        const words = this._entry.get_text().trim();
        // A file says nothing by itself, and a text does.
        if (!words && (this._what.files.length || !this._what.text.trim()))
            return;
        const what = this._what;
        this.close();
        this._send({...what, words});
    }

    close() {
        if (this._grab)
            Main.popModal(this._grab);
        this._grab = null;
        this._layer?.destroy();
        this._layer = null;
        this._entry = null;
    }
}

const MARKS = {works: '\u2026', done: '\u2713', asks: '?'};

export class Taco {
    // `icons` gives our icon in each dock, and `seen` whether his window is
    // what someone looks at right now.
    constructor({icons, seen}) {
        Object.assign(this, {_icons: icons, _seen: seen, _marks: []});
        global.display.connectObject('notify::focus-window', () => this._look(), this);
    }

    // 'works', 'done', 'asks', and anything else for nothing.
    is(how) {
        this._how = how in MARKS ? how : null;
        this._look();
    }

    _look() {
        // What was seen in his window needs no mark any more.
        if (this._seen() && this._how !== 'works')
            this._how = null;
        this._clear();
        if (!this._how || this._seen())
            return;
        for (const icon of this._icons()) {
            const mark = new St.Label({
                style_class: `talkos-mark talkos-mark-${this._how}`,
                text: MARKS[this._how],
                x_align: Clutter.ActorAlign.END,
                y_align: Clutter.ActorAlign.START,
                x_expand: true,
                y_expand: true,
            });
            (icon._iconContainer ?? icon).add_child(mark);
            // The dock makes its icons new now and then.
            mark.connect('destroy', () => {
                if (this._clears)
                    return;
                this._marks = this._marks.filter(one => one !== mark);
                this._again ||= GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
                    this._again = 0;
                    this._look();
                    return GLib.SOURCE_REMOVE;
                });
            });
            this._marks.push(mark);
        }
    }

    _clear() {
        this._clears = true;
        this._marks.forEach(mark => mark.destroy());
        this._marks = [];
        this._clears = false;
    }

    destroy() {
        global.display.disconnectObject(this);
        if (this._again)
            GLib.source_remove(this._again);
        this._again = 0;
        this._clear();
    }
}
