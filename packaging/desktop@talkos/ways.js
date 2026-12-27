// One bar on every desktop: Ubuntu's own, dressed like TalkOS. The ways to the
// desktops beside this one stand at its two ends, so they are in the same spot
// wherever someone is, and they go round: what is left of the first is the
// last. The time is in the middle and opens the settings.
//
// It stays Ubuntu's bar. The icons of other programs, the menus of the system
// and the way through it by keyboard are as they were, and taking this out
// leaves nothing of it.

import Clutter from 'gi://Clutter';
import St from 'gi://St';

import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const COLOR = /^#[0-9a-f]{6}$/i;

// "9:41 PM" with a color of its own for each part that has one.
function inColors(text, [hours, colon, minutes, rest]) {
    // In front of its colon stands a sign that says which way to read.
    const found = text.match(/^(.*?)(\d{1,2})(\u200e?[:\u2236])(\d{2})(.*)$/s);
    const safe = part => part.replace(/&/g, '&amp;').replace(/</g, '&lt;');
    const say = (part, color) => COLOR.test(color ?? '') && part
        ? `<span foreground="${color}">${safe(part)}</span>` : safe(part);
    if (!found)
        return say(text, rest);
    const [, before, h, c, m, after] = found;
    return say(before, rest) + say(h, hours) + say(c, colon) + say(m, minutes) + say(after, rest);
}

export class Ways {
    // `besides` gives the names left and right of a desktop, `names` all of
    // them, `go` goes to that side, and `openSettings` opens the settings.
    constructor(settings, {besides, names, go, openSettings}) {
        Object.assign(this, {_settings: settings, _besides: besides, _names: names, _go: go,
            _openSettings: openSettings});
        this._buttons = [false, true].map(right => {
            const one = new St.Button({
                style_class: 'talkos-way',
                can_focus: true,
                visible: false,
                y_align: Clutter.ActorAlign.CENTER,
                // The arrow stays in its spot, whatever name stands beside it.
                child: new St.Label({
                    x_expand: true,
                    x_align: right ? Clutter.ActorAlign.END : Clutter.ActorAlign.START,
                    y_align: Clutter.ActorAlign.CENTER,
                }),
            });
            one.connect('clicked', () => this._go(right));
            return one;
        });
        const {_leftBox: left, _rightBox: right} = Main.panel;
        left.insert_child_at_index(this._buttons[0], 0);
        right.insert_child_at_index(this._buttons[1], right.get_n_children());
        // Another program that comes later would push it out of its corner.
        right.connectObject('child-added', (_, child) => {
            if (child !== this._buttons[1])
                right.set_child_above_sibling(this._buttons[1], null);
        }, this);
        settings.connectObject('changed::bar-look', () => this._dress(), this);
    }

    destroy() {
        this._settings.disconnectObject(this);
        Main.panel._rightBox.disconnectObject(this);
        this._takeOver(false);
        this._buttons.forEach(one => one.destroy());
        this._buttons = [];
    }

    // The bar is there on every desktop, and it is ours to dress.
    get on() {
        return this._settings.get_boolean('way-buttons') && !this._settings.get_boolean('hide-top-bar');
    }

    look(own) {
        const on = own && this.on;
        const names = on ? this._besides() : ['', ''];
        this._buttons.forEach((one, right) => {
            const name = names[right];
            one.child.text = right ? `${name}  \u203a` : `\u2039  ${name}`;
            one.accessible_name = name;
            one.visible = name !== '';
        });
        if (on)
            this._sameWidth();
        this._takeOver(on);
    }

    // As wide as the longest name asks for, so that nothing beside them moves
    // from one desktop to the next.
    _sameWidth() {
        const names = this._names();
        const [one] = this._buttons;
        const now = [...names, one.get_theme_node().get_font().to_string()].join('\n');
        if (now === this._fits)
            return;
        this._fits = now;
        const said = one.child.text;
        one.width = -1;
        const width = Math.max(...names.map(name => {
            one.child.text = `\u2039  ${name}`;
            return one.get_preferred_width(-1)[1];
        }));
        one.child.text = said;
        this._buttons.forEach(button => (button.width = Math.ceil(width)));
    }

    _takeOver(on) {
        if (on === !!this._ours)
            return;
        this._ours = on;
        const clock = Main.panel.statusArea.dateMenu;
        if (on) {
            Main.panel.add_style_class_name('talkos-bar');
            this._injected = new InjectionManager();
            const ours = this;
            // The key for the calendar and the messages still opens those.
            this._injected.overrideMethod(Main.panel, 'toggleCalendar', usual => function () {
                ours._calendar = true;
                try {
                    usual.call(this);
                } finally {
                    ours._calendar = false;
                }
            });
            if (clock?.menu) {
                this._injected.overrideMethod(clock.menu, 'toggle', usual => function () {
                    if (ours._calendar || this.isOpen)
                        usual.call(this);
                    else
                        ours._openSettings();
                });
            }
            clock?._clockDisplay?.connectObject('notify::text', () => this._dress(), this);
        } else {
            this._injected?.clear();
            this._injected = null;
            clock?._clockDisplay?.disconnectObject(this);
            Main.panel.remove_style_class_name('talkos-bar');
        }
        this._dress();
    }

    // The colors of his window: the paper, the letters, and the parts of the
    // time. Empty for what is as usual.
    _dress() {
        const [paper, ink, ...time] = this._settings.get_strv('bar-look');
        const colors = [
            COLOR.test(paper ?? '') ? `background-color: ${paper};` : '',
            COLOR.test(ink ?? '') ? `color: ${ink};` : ''].join(' ');
        Main.panel.set_style(this._ours && colors.trim() ? colors : null);
        const said = Main.panel.statusArea.dateMenu?._clockDisplay;
        if (!said || this._dressing)
            return;
        this._dressing = true;
        const text = said.text;
        said.clutter_text.use_markup = false;
        if (this._ours && time.some(color => COLOR.test(color)))
            said.clutter_text.set_markup(inColors(text, time));
        else
            said.text = text;
        this._dressing = false;
    }
}
