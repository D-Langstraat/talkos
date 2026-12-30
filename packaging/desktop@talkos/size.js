// ============================================================================
// File: packaging/desktop@talkos/size.js
// Module: Screen Size (GNOME extension)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// How big everything on the screen is: a new size is tried for a moment, with
// a question on the screen, and kept when someone says so there or in the
// TalkOS window.
//
// GNOME has a question of its own for this. It takes the keyboard from every
// window, so nobody could type "keep", and it is only used here for keeping a
// size that somebody has said yes to already.
//
// What someone chose also counts when the screen changes, like another
// monitor, or a virtual machine whose window got bigger. GNOME starts over at
// 100% then.
//
// Words used here: a "mode" is one resolution with its number of pictures a
// second, and a "size" is the scale, where 1 is 100%. Both come from Mutter,
// the part of GNOME that draws the windows, over D-Bus. Its answers are lists
// without names, so many values are picked out by their position.
// ============================================================================

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// How long the question stays before the old size comes back.
const SECONDS = 25;
// A screen usually has about this many lines at the usual size.
const USUAL_LINES = 1100;
// The two ways that Mutter can apply a change: until something else is set, or
// written down for every login.
const JUST_NOW = 1;
const FOR_GOOD = 2;

// Sizes are numbers with a fraction, and those are rarely exactly the same.
const near = (a, b) => Math.abs(a - b) < 0.02;
const percent = size => Math.round(size * 100);

// Calls one method of Mutter's display service. `params` is a GLib.Variant or
// null. Returns a promise with the answer as plain lists and values, or with
// the error.
function displayConfig(method, params) {
    return new Promise((resolve, reject) => {
        Gio.DBus.session.call('org.gnome.Mutter.DisplayConfig',
            '/org/gnome/Mutter/DisplayConfig', 'org.gnome.Mutter.DisplayConfig',
            method, params, null, Gio.DBusCallFlags.NONE, -1, null,
            (bus, result) => {
                try {
                    resolve(bus.call_finish(result).recursiveUnpack());
                } catch (e) {
                    reject(e);
                }
            });
    });
}

// What the main screen can do, and how big things are on it. Returns one object
// with the raw answer of Mutter and what about() says about the present mode.
// `serial` has to go back with a change, so Mutter can refuse one that was made
// for screens that are no longer there.
async function look() {
    const [serial, monitors, logical] = await displayConfig('GetCurrentState', null);
    const modeOf = connector => {
        const [, modes] = monitors.find(([[name]]) => name === connector);
        return modes.find(mode => mode[6]['is-current']);
    };
    const main = logical.find(monitor => monitor[4]) ?? logical[0];
    const connector = main[5][0][0];
    const [, modes] = monitors.find(([[name]]) => name === connector);
    return {serial, logical, modeOf, main, modes, size: main[2], ...about(modeOf(connector))};
}

// What there is to know about one resolution: the sizes it can have, a function
// for the nearest of them, the size that things usually have, and its lines.
function about(mode) {
    const sizes = [...mode[5]].sort((a, b) => a - b);
    const nearest = wanted => sizes.reduce(
        (a, b) => Math.abs(b - wanted) < Math.abs(a - wanted) ? b : a);
    return {mode, sizes, nearest, usual: nearest(mode[2] / USUAL_LINES), lines: mode[2]};
}

// A mode by its numbers, like "1920x1080".
const named = mode => `${mode[1]}x${mode[2]}`;

// The one with these numbers, and as many pictures a second as now or the
// next best.
function modeNamed(modes, name, now) {
    const all = modes.filter(mode => named(mode) === name);
    return all.sort((a, b) => Math.abs(a[3] - now[3]) - Math.abs(b[3] - now[3]))[0];
}

// The next resolution that makes everything bigger, or smaller, and still
// fits the shape of the screen. From a very fine one it goes right to where
// things have the usual size.
function nextMode({modes, mode, lines}, bigger) {
    const shape = mode[1] / mode[2];
    const fits = modes.filter(m => m[2] >= 720 &&
        (bigger ? m[2] < lines * 0.95 && m[1] < mode[1] : m[2] > lines * 1.05 && m[1] > mode[1]));
    const aim = bigger ? Math.min(USUAL_LINES, lines * 0.85) : lines * 1.2;
    // The best fit is the lowest number: how far off the lines are, and three
    // times as much for another shape, because a wrong shape looks stretched.
    const far = m => Math.abs(m[2] - aim) / aim + 3 * Math.abs(m[1] / m[2] - shape) / shape;
    return fits.sort((a, b) => far(a) - far(b))[0];
}

// Sets a resolution and a size for the main screen. `screen` is what look()
// gave, and `how` is JUST_NOW or FOR_GOOD. Mutter refuses what the screen does
// not support, and then this ends with an error. The other screens keep theirs.
async function apply(screen, {mode, size}, how) {
    const {serial, logical, modeOf, main} = screen;
    const modeFor = (monitor, connector) => monitor === main && connector === main[5][0][0]
        ? mode : modeOf(connector);
    if (logical.length > 1 && logical.some(monitor => monitor[1] !== logical[0][1]))
        throw new Error('These screens are not side by side.');
    // A bigger screen takes less room, so the ones beside it move along.
    let left = 0;
    const next = [...logical].sort((a, b) => a[0] - b[0]).map(monitor => {
        const [, y, scale, transform, primary, parts] = monitor;
        const its = monitor === main ? size : scale;
        // A screen that was turned on its side has an odd number here. Its
        // height is what counts for the width.
        const [, across, down] = modeFor(monitor, parts[0][0]);
        const x = left;
        left += Math.round((transform % 2 ? down : across) / its);
        return [x, y, its, transform, primary,
            parts.map(([connector]) => [connector, modeFor(monitor, connector)[0], {}])];
    });
    const go = () => displayConfig('ApplyMonitorsConfig', new GLib.Variant(
        '(uua(iiduba(ssa{sv}))a{sv})', [serial, how, next, {}]));
    if (how !== FOR_GOOD)
        return go();
    // The yes is there already, so GNOME doesn't have to ask for it again.
    const wm = global.window_manager;
    const theirs = GObject.signal_handler_find(wm, {signalId: 'confirm-display-change'});
    const ours = wm.connect('confirm-display-change', () => wm.complete_display_change(true));
    if (theirs)
        GObject.signal_handler_block(wm, theirs);
    try {
        return await go();
    } finally {
        wm.disconnect(ours);
        if (theirs)
            GObject.signal_handler_unblock(wm, theirs);
    }
}

// Keeps track of the size that people chose, and of a new one that is being
// tried out.
export class ScreenSize {
    constructor(settings) {
        this._settings = settings;
        Main.layoutManager.connectObject('monitors-changed', () => this._later(), this);
        this._later();
    }

    // Stops watching and closes an open question. The size stays as it is.
    destroy() {
        this._gone = true;
        Main.layoutManager.disconnectObject(this);
        if (this._waits)
            GLib.source_remove(this._waits);
        this._waits = 0;
        this._closeQuestion();
    }

    // Returns how big everything is now and how big it was, in percent, and
    // the resolution now and before. When nothing changes, the last one is a
    // resolution that would do it.
    // `wish` is "look", "modes", "suits", "bigger", "smaller", "normal",
    // "finer", "coarser", a resolution like "1920x1080" or a number of percent.
    // `words` holds the texts for the question on the screen.
    async change(wish, words) {
        const screen = await look();
        const {sizes, usual, size: was, mode, modes} = screen;
        const next = {mode, size: null};
        const other = bigger => named(nextMode(screen, bigger) ?? mode);
        if (wish === 'look')
            return [percent(usual), percent(was), named(mode), other(true)];
        if (wish === 'modes') {
            const all = [...new Set(modes.map(named))].filter(name => Number(name.split('x')[1]) >= 600);
            return [percent(usual), percent(was), named(mode), all.join(' ')];
        }
        if (/^\d+x\d+$/.test(wish) || ['normal', 'finer', 'coarser'].includes(wish)) {
            next.mode = wish === 'normal' ? modes.find(m => m[6]['is-preferred']) ?? mode
                : wish === 'finer' ? nextMode(screen, false)
                    : wish === 'coarser' ? nextMode(screen, true)
                        : modeNamed(modes, wish, mode);
            if (!next.mode)
                return [percent(was), percent(was), named(mode), other(wish !== 'finer')];
            const its = about(next.mode);
            const chosen = this._settings.get_double('size-chosen');
            next.size = its.nearest(its.usual * (chosen > 0 && wish !== 'normal' ? chosen : 1));
        } else if (wish === 'suits' && usual > was + 0.02) {
            // "It's all too tiny": in one go to how big things usually are.
            // When it is that already, one step more.
            next.size = usual;
        } else if (wish === 'bigger' || wish === 'suits') {
            next.size = sizes.find(size => size > was + 0.15);
        } else if (wish === 'smaller') {
            next.size = sizes.findLast(size => size < was - 0.15);
        } else {
            next.size = sizes.find(size => near(size, Number(wish) / 100));
        }
        if (!next.size || near(next.size, was) && next.mode === mode)
            return [percent(was), percent(was), named(mode), other(wish !== 'smaller')];
        // Trying one after the other, "back" means where it all began.
        const from = this._question ? this._trial.from : {mode, size: was};
        this._closeQuestion();
        this._trial = {from, to: next};
        await apply(screen, next, JUST_NOW);
        this._ask(words);
        return [percent(next.size), percent(from.size), named(next.mode), named(from.mode)];
    }

    // The answer to the question: `keep` is true or false. It may also come late,
    // and then it still counts. Returns the same four things as change().
    async answer(keep) {
        const trial = this._trial;
        if (!trial)
            throw new Error('No size was tried.');
        this._closeQuestion();
        const screen = await look();
        const wanted = keep ? trial.to : trial.from;
        // A virtual machine makes up new resolutions as it goes.
        const mode = screen.modes.find(m => m[0] === wanted.mode[0]) ?? screen.mode;
        const next = {mode, size: about(mode).nearest(wanted.size)};
        if (keep) {
            this._remember(about(mode), next.size);
            await apply(screen, next, FOR_GOOD);
        } else if (!near(next.size, screen.size) || mode !== screen.mode) {
            await apply(screen, next, JUST_NOW);
        }
        return [percent(next.size), percent(trial.from.size), named(mode), named(trial.from.mode)];
    }

    // Writes down what someone chose, as a share of the usual size and not as
    // the size itself. That way it also makes sense on a screen with more or
    // fewer lines.
    _remember({usual, lines}, size) {
        this._settings.set_double('size-chosen', size / usual);
        this._settings.set_int('size-lines', lines);
        this._seen = {lines, size};
    }

    // Puts the question on the screen, in nobody's way: every window can still be
    // used. `asks` has "{seconds}" in it for the countdown. When that reaches zero
    // the old size comes back by itself, because someone who can not read the
    // screen anymore can not press a button either.
    _ask({asks, keep, back}) {
        const box = new St.BoxLayout({
            style_class: 'talkos-size-question', reactive: true, can_focus: true,
        });
        const label = new St.Label({y_align: Clutter.ActorAlign.CENTER, y_expand: true});
        box.add_child(label);
        for (const [text, keeps] of [[keep, true], [back, false]]) {
            const button = new St.Button({
                label: text, style_class: keeps ? 'button keeps' : 'button', can_focus: true,
            });
            button.connect('clicked', () => {
                this.answer(keeps).catch(e => logError(e, 'the screen size stays as it is'));
            });
            box.add_child(button);
        }
        let left = SECONDS;
        const tell = () => {
            label.text = asks.replace('{seconds}', `${left}`);
        };
        tell();
        Main.layoutManager.addTopChrome(box);
        const place = () => {
            const area = Main.layoutManager.primaryMonitor;
            const [, width] = box.get_preferred_width(-1);
            box.set_position(area.x + Math.round((area.width - width) / 2),
                area.y + Math.round(area.height / 3));
        };
        place();
        const ticks = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 1, () => {
            left -= 1;
            if (left > 0) {
                tell();
                place();
                return GLib.SOURCE_CONTINUE;
            }
            this._question.ticks = 0;
            this.answer(false).catch(e => logError(e, 'the screen size did not go back'));
            return GLib.SOURCE_REMOVE;
        });
        this._question = {box, ticks};
    }

    // Takes the question away and stops its countdown. Does nothing without
    // one.
    _closeQuestion() {
        if (!this._question)
            return;
        const {box, ticks} = this._question;
        this._question = null;
        if (ticks)
            GLib.source_remove(ticks);
        box.destroy();
    }

    // A screen changes in several steps, so wait until it is quiet.
    _later() {
        if (this._waits)
            GLib.source_remove(this._waits);
        this._waits = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 1500, () => {
            this._waits = 0;
            this._screenChanged().catch(e => logError(e, 'the screen keeps the size it has'));
            return GLib.SOURCE_REMOVE;
        });
    }

    // Looks at the screen after a change. On another screen the chosen size is
    // set again. On the same screen a new size came from Ubuntu's own settings,
    // and is written down as what people want.
    async _screenChanged() {
        const chosen = this._settings.get_double('size-chosen');
        if (chosen <= 0 || this._question)
            return;
        const screen = await look();
        if (this._gone || this._question)
            return;
        const {lines, size, usual, nearest} = screen;
        const seen = this._seen ?? {lines: this._settings.get_int('size-lines')};
        if (seen.lines === lines) {
            // Same screen, another size: set somewhere else, and that counts.
            if (!near(size, seen.size ?? nearest(usual * chosen)))
                this._remember(screen, size);
            else
                this._seen = {lines, size};
            return;
        }
        const wanted = nearest(usual * chosen);
        this._seen = {lines, size: wanted};
        if (!near(size, wanted))
            await apply(screen, {mode: screen.mode, size: wanted}, JUST_NOW);
    }
}

// END OF FILE
