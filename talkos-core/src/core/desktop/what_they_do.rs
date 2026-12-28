//! What each setting is for, in plain words. A name like "bounce keys" says
//! that to nobody, and a model that only sees the name picks the wrong one.

/// What the setting does while it is on, or what it is.
pub fn of(name: &str) -> Option<&'static str> {
    let found = ABOUT.iter().find(|(of, _)| *of == name);
    found.map(|(_, about)| *about)
}

/// All of it, by the name of the setting.
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    ABOUT.iter().copied()
}

const ABOUT: &[(&str, &str)] = &[
    (
        "text size",
        "how large letters and words are, for easier reading",
    ),
    (
        "pointer size",
        "how large the arrow of the mouse is, so it's easy to find",
    ),
    (
        "pointer speed",
        "how far the arrow goes when the mouse moves, and faster means less moving of the hand",
    ),
    (
        "tap to click",
        "a light touch on the touchpad counts as a click, without pressing it down",
    ),
    (
        "left-handed mouse",
        "swaps the left and the right button of the mouse",
    ),
    ("clock", "12 hours with am and pm, or 24 hours like 18:00"),
    (
        "seconds on the clock",
        "the time shows seconds and moves each second",
    ),
    (
        "weekday on the clock",
        "the day of the week, like monday, stands next to the time",
    ),
    (
        "battery percentage",
        "shows how full the battery is as a number",
    ),
    (
        "animations",
        "windows and menus slide, fade and move when they open or close",
    ),
    (
        "accent color",
        "the color of buttons, highlights and folders everywhere",
    ),
    (
        "dock",
        "on which side of the screen the bar with the app icons is",
    ),
    (
        "dock in sight",
        "the bar with the app icons can be seen at all",
    ),
    (
        "dock hiding",
        "the bar with the app icons goes away until the mouse comes to the edge, for more room",
    ),
    ("home icon", "an icon for the own folder on the desktop"),
    ("trash icon", "an icon for deleted files on the desktop"),
    (
        "drive icons",
        "icons for disks and usb sticks on the desktop",
    ),
    ("top bar", "the bar along the top of the screen can be seen"),
    ("corner clock", "a clock in a corner of the desktop"),
    (
        "place of the clock",
        "in which corner the clock on the desktop is",
    ),
    (
        "arrow to the next desktop",
        "an arrow at the edge that leads to the desktop beside this one",
    ),
    (
        "side of the arrow",
        "on which side the arrow to the next desktop is",
    ),
    ("same bar on every desktop", "each desktop has the same bar"),
    (
        "what the time opens",
        "a click on the time opens the calendar or the settings",
    ),
    (
        "double click on the time",
        "two quick clicks on the time open the other one",
    ),
    (
        "look of the desktop buttons",
        "names, arrows or dots for going to another desktop",
    ),
    (
        "color of the desktop buttons",
        "the color of the buttons that go to another desktop",
    ),
    (
        "coming to me after a drop on the taco",
        "the desktop with the smart terminal comes up after a file is dropped on the taco",
    ),
    (
        "super key",
        "the windows key shows all windows when it's pressed alone",
    ),
    (
        "screen timeout",
        "after how long without a touch the screen turns off and goes black",
    ),
    (
        "night light",
        "warmer, more orange colors in the evening, easier on the eyes and on sleep",
    ),
    ("do not disturb", "no messages pop up"),
    (
        "event sounds",
        "beeps and dings of the system when something happens",
    ),
    (
        "high contrast",
        "stronger differences between colors, easier to tell things apart",
    ),
    (
        "screen reader",
        "reads out loud what is on the screen, for people who can't see it",
    ),
    ("magnifier", "zooms in on a part of the screen"),
    (
        "on-screen keyboard",
        "a keyboard on the screen to type by mouse or touch",
    ),
    (
        "centered dock icons",
        "the app icons are in the middle of their bar",
    ),
    (
        "dock icon size",
        "how large the pictures of the apps in their bar are",
    ),
    (
        "app icon size",
        "how large the pictures are where all apps are shown",
    ),
    (
        "place of new desktop icons",
        "in which corner a new icon on the desktop goes",
    ),
    (
        "desktop icon size",
        "how large the icons on the desktop are",
    ),
    (
        "long dock",
        "the bar with the app icons reaches from one edge of the screen to the other",
    ),
    (
        "dock on every screen",
        "with two or more monitors, each of them has the bar with the app icons",
    ),
    (
        "trash in the dock",
        "the bin for deleted files is in the bar with the app icons",
    ),
    (
        "drives in the dock",
        "disks and usb sticks show up in the bar with the app icons",
    ),
    (
        "apps button in the dock",
        "the button that shows all apps is in the bar",
    ),
    (
        "hot corner",
        "all windows spread out when the mouse is pushed into the top left corner",
    ),
    (
        "window buttons",
        "on which side of a window the buttons to close it are",
    ),
    (
        "cursor blinking",
        "the line where text is typed flashes on and off",
    ),
    ("middle-click paste", "pressing the mouse wheel pastes text"),
    (
        "mouse acceleration",
        "a fast move of the mouse takes the arrow further than a slow one",
    ),
    (
        "touchpad",
        "the pad of a laptop for moving the pointer works at all",
    ),
    (
        "key repeat",
        "holding a key down types its letter again and again",
    ),
    (
        "speed of repeating keys",
        "how fast a letter comes again while its key is held down",
    ),
    (
        "sticky keys",
        "keys like ctrl and shift can be pressed one after the other in place of together",
    ),
    (
        "slow keys",
        "a key only counts after it was held for a moment",
    ),
    (
        "bounce keys",
        "a second press right after the first is ignored, for shaky hands",
    ),
    ("mouse keys", "the number keys move the pointer"),
    (
        "screen rotation",
        "the picture turns along when the computer is turned on its side",
    ),
    (
        "automatic brightness",
        "the screen gets brighter and darker by itself with the light in the room",
    ),
    (
        "automatic sleep",
        "the computer goes to sleep by itself when nobody uses it",
    ),
    (
        "time until it sleeps on battery",
        "how long nobody uses it before it sleeps, without the charger",
    ),
    (
        "time until it sleeps when plugged in",
        "how long nobody uses it before it sleeps, with the charger in",
    ),
    (
        "power button",
        "what happens when the power button is pressed",
    ),
    (
        "automatic screen lock",
        "after a while away it wants the password again",
    ),
    (
        "notifications on the lock screen",
        "messages can be read by anyone while the screen is locked",
    ),
    (
        "location services",
        "apps can find out where this computer is",
    ),
    (
        "list of recent files",
        "keeps a list of the files and documents that were opened",
    ),
    (
        "window snapping",
        "a window that is dragged to the side of the screen fills that half",
    ),
    (
        "suggestions while snapping",
        "after one window fills a half, other windows are offered for the other half",
    ),
    (
        "snapped windows as a group",
        "windows side by side come to the front together",
    ),
    (
        "desktops that come and go",
        "there is always one more empty desktop, and unused ones go away",
    ),
    (
        "desktops on the main screen only",
        "a second monitor keeps its windows when the desktop changes",
    ),
    (
        "switching within this desktop only",
        "alt and tab shows only the windows of this desktop, not those of the others",
    ),
    (
        "dimming the screen",
        "the screen gets darker after a while without a touch, before it turns off",
    ),
    (
        "power saver when the battery is low",
        "the computer slows down to save power when the battery is nearly empty",
    ),
    (
        "shapes on switches",
        "a small mark on each switch shows whether it's on or off",
    ),
    (
        "scrollbars in sight",
        "the bars for moving a page up and down don't disappear",
    ),
    (
        "beep for caps lock",
        "a sound when caps lock or num lock goes on or off",
    ),
    (
        "flash in place of a sound",
        "the screen lights up when the computer would beep, for people who can't hear it",
    ),
    (
        "ring around the pointer with Ctrl",
        "pressing ctrl shows where the mouse pointer is",
    ),
    (
        "time for a double click",
        "how much time there may be between the two clicks, and longer is easier for slow hands",
    ),
    (
        "clicking by hovering",
        "holding the pointer still on something clicks it",
    ),
    (
        "windows that follow the mouse",
        "the window under the pointer is in use without a click",
    ),
    (
        "time until the lock",
        "how long after the screen goes black it wants the password",
    ),
    (
        "lock on suspend",
        "it wants the password again after sleep or a closed lid",
    ),
    (
        "screen time limit",
        "says when i have been at the computer for long enough today",
    ),
    (
        "screen time a day",
        "how many hours a day at the computer are enough",
    ),
    (
        "gray screen at the limit",
        "the colors go away when the time for today is used up",
    ),
    (
        "break reminders",
        "tells me to look away for a moment or to stand up now and then",
    ),
    (
        "network proxy",
        "the web goes through another computer first, like at some offices",
    ),
    (
        "block on new USB devices while locked",
        "a usb stick that is plugged in while the screen is locked does nothing",
    ),
    (
        "deleting temporary files by itself",
        "old files that programs left behind are cleaned up by themselves",
    ),
    (
        "emptying the trash after 30 days",
        "deleted files are gone for good after a month",
    ),
    (
        "error reports",
        "sends a report to the makers of ubuntu when a program crashes",
    ),
    ("camera for apps", "apps may use the camera"),
    (
        "volume above 100%",
        "the sound can go louder than its usual most",
    ),
    (
        "week numbers",
        "the calendar shows which week of the year it is",
    ),
    (
        "date in the clock",
        "the day of the month stands next to the time",
    ),
    (
        "keyboard layout for each window",
        "each window remembers its own keyboard language",
    ),
    (
        "touchpad off while typing",
        "the touchpad stops while typing, so a hand on it does nothing",
    ),
    (
        "right click on the touchpad",
        "a right click is two fingers at once, or a press in the corner",
    ),
    (
        "time zone by itself",
        "the clock follows the place where the computer is",
    ),
    (
        "what a new drive starts",
        "a question or a program comes up when a usb stick is plugged in",
    ),
    (
        "warmth of night light",
        "how orange or yellow the screen gets in the evening, and cooler is less of it",
    ),
    (
        "scroll direction",
        "which way a page moves with the wheel or two fingers",
    ),
];
