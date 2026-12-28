// One bar on every desktop: Ubuntu's own, dressed like TalkOS. The ways to the
// desktops beside this one stand at its two ends, so they are in the same spot
// wherever someone is, and they go round: what is left of the first is the
// last. The time is in the middle and opens the settings.
//
// It stays Ubuntu's bar. The icons of other programs, the menus of the system
// and the way through it by keyboard are as they were, and taking this out
// leaves nothing of it.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Two clicks within this many milliseconds are one double click, as in every
// other window. By when they were made, since a busy computer hears them late.
const twice = () => Clutter.Settings.get_default()?.double_click_time ?? 400;

const COLOR = /^#[0-9a-f]{6}$/i;

// Whether dark letters are what can be read on it.
function isLight(paper) {
    if (!COLOR.test(paper ?? ''))
        return false;
    const [red, green, blue] = [1, 3, 5].map(at => parseInt(paper.slice(at, at + 2), 16));
    return red * 0.299 + green * 0.587 + blue * 0.114 > 150;
}

// "9:41 PM" in its parts, each with a color of its own where it has one.
function inParts(text, [hours, colon, minutes, rest]) {
    const found = text.match(/^(.*?)(\d{1,2})(\u200e?[:\u2236])(\d{2})(.*)$/s);
    if (!found)
        return [[text, rest]];
    const [, before, h, c, m, after] = found;
    return [[before, rest], [h, hours], [c, colon], [m, minutes], [after, rest]]
        .filter(([part]) => part);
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
        this._buttons.forEach(one => {
            one.connect('notify::hover', () => this._nameIt(one));
            one.connect('key-focus-in', () => this._nameIt(one));
            one.connect('key-focus-out', () => this._nameIt(one));
        });
        // Where the time opens the calendar, the settings are beside the sound.
        this._gear = new St.Button({
            style_class: 'panel-button talkos-gear',
            can_focus: true,
            visible: false,
            accessible_name: 'TalkOS',
            child: new St.Icon({
                icon_name: 'emblem-system-symbolic', style_class: 'system-status-icon'}),
        });
        this._gear.connect('clicked', () => this._openSettings());
        // Another program that comes later would push it out of its corner.
        const {_rightBox: right} = Main.panel;
        right.connectObject('child-added', (_, child) => {
            if (this._at === 'ends' && child !== this._buttons[1])
                right.set_child_above_sibling(this._buttons[1], null);
        }, this);
        this._stand();
        settings.connectObject(
            'changed::bar-look', () => this._dress(),
            'changed::time-opens', () => this._placeGear(),
            'changed::way-color', () => this._color(),
            'changed::way-look', () => {
                this._stand();
                this.look(this._own);
            }, this);
    }

    get _opensCalendar() {
        return this._settings.get_string('time-opens') === 'calendar';
    }

    _placeGear() {
        const system = Main.panel.statusArea.quickSettings?.container;
        const box = system?.get_parent();
        this._gear.visible = !!(this._ours && box && this._opensCalendar);
        if (!this._gear.visible)
            return;
        this._gear.get_parent()?.remove_child(this._gear);
        box.insert_child_below(this._gear, system);
    }

    // One click opens what they chose, and two of them the other one, where
    // they want that.
    _pressedTime(menu, usual) {
        const two = this._settings.get_boolean('time-twice');
        if (this._opensCalendar) {
            this._opened = two ? global.get_current_time() : 0;
            usual.call(menu);
            return;
        }
        if (!two) {
            this._openSettings();
            return;
        }
        // The settings wait for as long as a second click may come.
        if (this._soon) {
            this._notSoon();
            usual.call(menu);
            return;
        }
        this._soon = GLib.timeout_add(GLib.PRIORITY_DEFAULT, twice(), () => {
            this._soon = 0;
            this._openSettings();
            return GLib.SOURCE_REMOVE;
        });
    }

    // An open calendar closes at a second click, whoever hears that one.
    _closedAgain() {
        const second = this._opened && global.get_current_time() - this._opened < twice();
        this._opened = 0;
        if (second)
            this._openSettings();
    }

    _notSoon() {
        if (this._soon)
            GLib.source_remove(this._soon);
        this._soon = 0;
    }

    // 'names', 'arrows' or 'dots'.
    get _sort() {
        return this._settings.get_string('way-look');
    }

    // The ones with names stand at the two ends of the bar, the small ones on
    // both sides of the time, as far from it as each other, so that the time
    // stays in the middle.
    _stand() {
        const sort = this._sort;
        const at = sort === 'names' ? 'ends' : 'time';
        this._nameIt(null);
        this._buttons.forEach(one => {
            for (const small of ['talkos-way-arrows', 'talkos-way-dots'])
                one.remove_style_class_name(small);
            if (at === 'time')
                one.add_style_class_name(`talkos-way-${sort}`);
            one.child.x_align = at === 'time' ? Clutter.ActorAlign.CENTER
                : one === this._buttons[1] ? Clutter.ActorAlign.END : Clutter.ActorAlign.START;
            one.width = -1;
        });
        this._fits = null;
        this._color();
        if (at === this._at)
            return;
        this._at = at;
        const [first, last] = this._buttons;
        this._buttons.forEach(one => one.get_parent()?.remove_child(one));
        const {_leftBox: left, _centerBox: center, _rightBox: right} = Main.panel;
        if (at === 'ends') {
            left.insert_child_at_index(first, 0);
            right.insert_child_at_index(last, right.get_n_children());
        } else {
            const time = Main.panel.statusArea.dateMenu?.container;
            const inside = time?.get_parent() === center;
            center.insert_child_at_index(first,
                inside ? center.get_children().indexOf(time) : 0);
            center.insert_child_at_index(last,
                inside ? center.get_children().indexOf(time) + 1 : center.get_n_children());
        }
    }

    // A color of their own, or that of the time.
    _color() {
        const own = this._settings.get_string('way-color');
        const [, ink, hours] = this._settings.get_strv('bar-look');
        const color = [own, this._sort === 'names' ? ink : hours].find(c => COLOR.test(c ?? ''));
        this._buttons.forEach(one => one.child.set_style(color ? `color: ${color};` : null));
    }

    // Small ones say where they lead while the pointer or the keys are on them.
    _nameIt(one) {
        this._said?.destroy();
        this._said = null;
        if (!one || this._sort === 'names' || !(one.hover || one.has_key_focus()))
            return;
        this._said = new St.Label({style_class: 'talkos-way-name', text: one.accessible_name});
        Main.layoutManager.addTopChrome(this._said);
        const [x, y] = one.get_transformed_position();
        const [wide, high] = one.get_transformed_size();
        this._said.set_position(
            Math.round(x + (wide - this._said.width) / 2), Math.round(y + high + 8));
    }

    destroy() {
        this._nameIt(null);
        this._settings.disconnectObject(this);
        Main.panel._rightBox.disconnectObject(this);
        this._takeOver(false);
        this._buttons.forEach(one => one.destroy());
        this._buttons = [];
        this._gear.destroy();
    }

    // The bar is there on every desktop, and it is ours to dress.
    get on() {
        return this._settings.get_boolean('way-buttons') && !this._settings.get_boolean('hide-top-bar');
    }

    look(own) {
        this._own = own;
        const on = own && this.on;
        const sort = this._sort;
        const names = on ? this._besides() : ['', ''];
        this._buttons.forEach((one, right) => {
            const name = names[right];
            const arrow = right ? '\u203a' : '\u2039';
            one.child.text = sort === 'dots' ? '\u25cf' : sort === 'arrows' ? arrow
                : right ? `${name}  ${arrow}` : `${arrow}  ${name}`;
            one.accessible_name = name;
            one.visible = name !== '';
        });
        // One of the two alone would push the time out of the middle.
        if (this._at === 'time' && names.some(name => name)) {
            this._buttons.forEach((one, right) => {
                one.visible = true;
                one.reactive = one.can_focus = names[right] !== '';
                one.opacity = names[right] ? 255 : 0;
            });
        } else {
            this._buttons.forEach(one => {
                one.reactive = one.can_focus = true;
                one.opacity = 255;
            });
        }
        if (on && this._at === 'ends')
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
                        ours._pressedTime(this, usual);
                });
                clock.menu.connectObject('open-state-changed', (_, open) => {
                    if (!open)
                        this._closedAgain();
                }, this);
            }
            clock?._clockDisplay?.connectObject('notify::text', () => this._dress(), this);
        } else {
            this._injected?.clear();
            this._injected = null;
            clock?._clockDisplay?.disconnectObject(this);
            clock?.menu?.disconnectObject(this);
            this._notSoon();
            Main.panel.remove_style_class_name('talkos-bar');
        }
        this._placeGear();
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
        // Ubuntu's own icons and dots are white, whatever is behind them.
        if (this._ours && isLight(paper))
            Main.panel.add_style_class_name('talkos-bar-light');
        else
            Main.panel.remove_style_class_name('talkos-bar-light');
        this._color();
        const said = Main.panel.statusArea.dateMenu?._clockDisplay;
        this._parts?.destroy();
        this._parts = null;
        if (!said)
            return;
        // The shell paints a line of text in one color, so each part of the
        // time is a line of its own, in the place of the usual one.
        const colored = this._ours && time.some(color => COLOR.test(color));
        said.visible = !colored;
        if (!colored)
            return;
        this._parts = new St.BoxLayout({style_class: said.style_class});
        for (const [part, color] of inParts(said.text, time)) {
            this._parts.add_child(new St.Label({
                text: part,
                style: COLOR.test(color ?? '') ? `color: ${color};` : null,
                y_align: Clutter.ActorAlign.CENTER,
            }));
        }
        said.get_parent()?.insert_child_above(this._parts, said);
    }
}
