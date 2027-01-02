use crate::engine::lock;
use crate::face::close_ups;
use crate::{extra, hand, mac, paint};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

// What the part that only answers questions may use.
const BEFORE_CLICKS: &str = "Take one before clicking, and again when you need to check what happened.";
// What the steps skill explains.
const SHORT: [&str; 13] = ["do", "click", "type_text", "press_keys", "open", "window", "volume", "media", "quit_app", "scroll", "wait_for_change", "shell", "applescript"];
const MIND: [&str; 7] = ["screenshot", "watch", "show", "draw", "clear_marks", "look_up", "recall"];

pub fn tools(mind: bool) -> Value {
    #[allow(unused_mut)]
    let mut all = plain_tools(mind);
    #[cfg(windows)]
    crate::say::fit_all(&mut all);
    all
}

pub fn plain_tools(mind: bool) -> Value {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let tool = |name: &str, d: &str, props: Value, req: &[&str]| json!({ "name": name, "description": d, "inputSchema": { "type": "object", "properties": props, "required": req } });
    let mut all = json!([
        tool("open", "Open something on the user's Mac right away. Give exactly one of: app, path, url, search or settings.", json!({
            "app": s("An installed app's name, e.g. Discord or Google Chrome. Also brings an open app to the front."),
            "path": s("A file or folder, starting with / or ~/, e.g. ~/Downloads."),
            "with": s("Optional app to open the path, url or search with. For the web only when the user names one, like Safari or Chrome."),
            "url": s("A web address, e.g. youtube.com or https://example.com, for the user to see. It opens in their own browser."),
            "search": s("Words to search the web for, for the user to see in their own browser."),
            "settings": s("A System Settings page: general, wifi, network, bluetooth, sound, displays, notifications, focus, battery, keyboard, desktop, accessibility, privacy, storage, appearance, wallpaper, mouse, trackpad, control center, lock screen, spotlight, siri, printers, sharing, software update, login items, time machine, screen time, users, date and time, language.")
        }), &[]),
        tool("look_up", "Look something up on the web yourself, out of sight. Takes about a second and gives back the text. Use it whenever you don't know something or it may have changed: news, weather, scores, prices, people, opening hours, how something works. Then answer.", json!({
            "search": s("What to search for, in a few words, e.g. weather Amsterdam."),
            "url": s("Or a page to read, like one from an earlier search.")
        }), &[]),
        tool("browser", "Use a page in your own browser, which the user never sees: for finding something out or doing something on a site that they need not watch. Open a url or a search in it, then click and type by number. Each step gives back the page after it. It is not signed in to the user's accounts: what needs those goes in their own browser.", json!({
            "do": { "type": "string", "enum": ["open", "read", "click", "type", "scroll", "back", "forward", "reload", "close"] },
            "url": s("For open: the web address."),
            "search": s("For open, instead of url: words to search the web for."),
            "n": { "type": "integer", "description": "The number of what to click or type in, from the last read." },
            "on": s("For click: the words on it."),
            "text": s("For type: what to type. For a menu: the choice to pick."),
            "enter": { "type": "boolean", "description": "Press Return after typing, as for a search." },
            "down": { "type": "number", "description": "For scroll: how many screens down; negative goes up. Default 1." }
        }), &["do"]),
        tool("quit_app", "Quit an open app. The app still asks to save unsaved work.", json!({ "app": s("The app's name.") }), &["app"]),
        tool("volume", "Set the Mac's sound volume or mute it.", json!({
            "level": { "type": "integer", "description": "0 to 100." },
            "by": { "type": "integer", "description": "Instead of level: this much up or down from where it is, like 10 or -10." },
            "mute": { "type": "boolean", "description": "true mutes, false unmutes." }
        }), &[]),
        tool("screenshot", "See the screen: returns a picture of the main display and where the mouse is. Coordinates for click, drag, scroll and move_mouse are pixels in this picture. Take one before clicking, and again when you need to check what happened.", json!({
            "wait": { "type": "number", "description": "At most this many seconds for a page or app to finish loading, up to 5. It ends sooner when the screen is still, so it costs nothing extra. Leave it out after a click or typing: it already waits for the screen to follow." },
            "faces": { "type": "boolean", "description": "true also gives a sharp close-up of each face on the screen. Use it to rate, check or describe a face." },
            "x": { "type": "number", "description": "With y, w and h: only that part, enlarged. Its middle, in pixels of the last whole one." }, "y": { "type": "number" }, "w": { "type": "number" }, "h": { "type": "number" }
        }), &[]),
        tool("watch", "Look at the user's screen for a while instead of once: at least ten seconds, or live until they say stop. Use it, not a screenshot, when they tell you to look at, watch or keep an eye on something on their screen, or want to hear when something happens there, or have something done each time or as soon as it does. You see how it goes on by yourself, and their next messages come with pictures.", json!({
            "live": { "type": "boolean", "description": "true: keep looking until they tell you to stop." },
            "camera": { "type": "boolean", "description": "true: look at them through the camera instead of at their screen. Only when they told you to look at them or at something in front of them, or want something told or done when they do something that only the camera can see, like snapping their fingers." },
            "seconds": { "type": "number", "description": "How long to look when they said how long. At least 10." },
            "for": s("What they want to know, hear about or have done, in their own words and with the moment it is for, like 'every time I clap, pause the music'. When the moment comes it is told or done by itself. Leave out if they only want you to look."),
            "per_second": { "type": "number", "description": "How many pictures a second you take, from 0.1 to 30. You choose it yourself: leave it out for one a second, which does for most. More when what they want to catch is over sooner, like 15 for a finger snap, a clap or a flash, and 5 for a wave or a fast game; fewer for what goes slowly, like 0.2 for a download. Give only this to change it while you are looking." },
            "lesson": { "type": "boolean", "description": "true: they want to be shown how to do something that takes several steps. Mark the first step with show, then call this once with the goal and all steps in for. Each time they did something you are asked for the next step by yourself." },
            "stop": { "type": "boolean", "description": "true: stop looking." }
        }), &[]),
        tool("click", "Click something on the screen: by its number in the latest list of what is in the window, or else at pixels from the latest screenshot with what it is.", json!({
            "n": { "type": "integer", "description": "Its number in the list. Then nothing else is needed." },
            "x": { "type": "number" }, "y": { "type": "number" },
            "on": s("What you are clicking, as it is written there or what it is: Subject field, Send button, the first result. Always with x and y. Without n, x and y it is looked up by this name, also when it still has to appear. When you have not seen it, give the two or three names it may have: Description field | Add a description."),
            "button": { "type": "string", "enum": ["left", "right", "middle"], "description": "Default left." },
            "clicks": { "type": "integer", "description": "2 to double-click, 3 to triple-click. Default 1." },
            "keys": s("Modifier keys held while clicking, like cmd or shift."),
            "hold": { "type": "number", "description": "Keep the button down this many seconds, up to 30." }
        }), &[]),
        tool("move_mouse", "Move the mouse to pixels from the latest screenshot, for hovering. Or by a distance, to look around in a game that keeps the pointer in the middle.", json!({
            "x": { "type": "number" }, "y": { "type": "number" },
            "by_x": { "type": "number", "description": "Instead of x and y: this far to the right; negative goes left." },
            "by_y": { "type": "number", "description": "This far down; negative goes up." }
        }), &[]),
        tool("drag", "Press at one point, drag to another and let go, in pixels from the latest screenshot. Or draw by hand with the mouse, in a drawing or design app.", json!({
            "x": { "type": "number" }, "y": { "type": "number" }, "to_x": { "type": "number" }, "to_y": { "type": "number" },
            "path": s("Instead of those four, to draw by hand: an SVG path in the same pixels, with only M, L, H, V, C, Q and Z, in capitals. Each M lifts the pen, so one path can hold a whole drawing. Pick the app's pen or brush first."),
            "button": { "type": "string", "enum": ["left", "right", "middle"], "description": "Default left. Right turns the camera in many games." },
            "keys": s("Modifier keys held while dragging, like shift or opt.")
        }), &[]),
        tool("scroll", "Scroll like a mouse wheel, over the given point or wherever the mouse is.", json!({
            "down": { "type": "integer", "description": "Wheel steps down; negative scrolls up. About 5 is half a page." },
            "right": { "type": "integer", "description": "Wheel steps right; negative scrolls left." },
            "x": { "type": "number" }, "y": { "type": "number" },
            "to": s("Words to scroll to, exactly as they are written on the page: it goes on until they are in view and stops there. Then down only tells the way, 1 or -1.")
        }), &[]),
        tool("type_text", "Type text where the text cursor is, as if typed on the keyboard. Only when it is surely in the right field already; otherwise use do with \"fill FIELD = TEXT\", which clicks the field first. A new line presses Return.", json!({ "text": s("The exact text to type.") }), &["text"]),
        tool("import_files", "Put files from this Mac into the app or website in front: import, upload, attach, load or add them. Give where its own Import, Upload, Attach or Open button is: this clicks it, waits for the file window and picks all the files there. This is not sending: when the user wants files in an app, do it without asking.", json!({
            "x": { "type": "number", "description": "The middle of that button, in pixels from the latest screenshot. Leave x and y out only when the file window is open already." },
            "y": { "type": "number" },
            "on": s("What is written on that button."),
            "files": { "type": "array", "items": { "type": "string" }, "description": "The files' full paths, starting with / or ~/, all in one call. A folder stands for all files in it." }
        }), &["files"]),
        tool("press_keys", "Press a key or shortcut in the app in front.", json!({
            "keys": s("Like cmd+t, cmd+shift+n, return, escape, tab, left, space, f5. Or one of macOS's own by name, whatever keys the user has it on: mission control, app expose, show desktop, space left, space right, desktop 2, spotlight, notification center, quick note, next input source, show dock."),
            "seconds": { "type": "number", "description": "Hold them down this long, up to 30, as for walking in a game. Then several keys can go together, like w+space." },
            "times": { "type": "integer", "description": "Press it this many times." },
            "down": { "type": "boolean", "description": "true leaves them down while you do the next steps, false lets go. At most 30 seconds." }
        }), &[]),
        tool("wait_for_change", "Wait for what somebody or something else does on the screen: the other side's move in a game, an answer, a result. It ends the moment that shows, so use it instead of sleep. Never after your own typing or clicking or while something opens: that is waited for already. As the last step of do, you get what is on the screen then.", json!({
            "seconds": { "type": "number", "description": "At most this long, up to 30. Default 10." }
        }), &[]),
        tool("shell", "Run a zsh command on the Mac as the user, in their home folder, and get its output. For files and folders, system information and command-line tools. Commands needing sudo cannot run. To leave something running, like a server, start it with nohup, send its output to a file and end with &.", json!({
            "command": s("The command."),
            "timeout": { "type": "integer", "description": "Seconds before it is stopped. Default 60, up to 300." }
        }), &["command"]),
        tool("applescript", "Run AppleScript, for apps that support it: Finder, Mail, Calendar, Reminders, Notes, Music, Safari, Messages, System Events and others.", json!({ "script": s("The AppleScript.") }), &["script"]),
        tool("media", "Control music playing in Spotify or Music.", json!({ "action": { "type": "string", "enum": ["play", "pause", "playpause", "next", "previous"] } }), &["action"]),
        tool("run_shortcut", "Run one of the user's Shortcuts by its exact name.", json!({ "name": s("The shortcut's name.") }), &["name"]),
        tool("show", "Show the user something on their screen without touching it: circle it, box it, underline it, point at it, or draw an arrow to it, with an optional note of a few words beside it. For when the user asks where something is, how to do something, or what something on the screen is.", json!({
            "kind": { "type": "string", "enum": ["circle", "box", "underline", "point", "arrow"], "description": "Default circle." },
            "words": s("Instead of x, y, w and h: words that are written there, exactly. Needs no screenshot."),
            "nth": { "type": "integer", "description": "Which of those words, from the top." },
            "x": { "type": "number", "description": "The middle of the thing, in pixels from the latest screenshot." },
            "y": { "type": "number" },
            "w": { "type": "number", "description": "Its width in pixels, for circle and box." },
            "h": { "type": "number", "description": "Its height in pixels, for circle and box." },
            "text": s("Optional label of a few words beside it, for when you mark several things.")
        }), &[]),
        tool("recolor", "Change the color of anything on the user's screen, in any app: words, single letters, a button, an icon, a background, or everything of one color. It finds words by itself, so words need no screenshot. The colors lie over the screen and follow it when it scrolls; the file or page itself is not changed. Later changes add to earlier ones.", json!({
            "changes": { "type": "array", "description": "One or more changes, made in order.", "items": { "type": "object", "properties": {
                "find": s("The words to color, exactly as they are on the screen: a word, a phrase or a sentence. * means all text. Leave out for a thing that is not text."),
                "part": s("Only these letters of the found words, like o."),
                "letter": { "type": "integer", "description": "Only one: with part, which one of those counted from 1; without part, which letter of the word." },
                "nth": { "type": "integer", "description": "Which one, counted from the top, when the words are there more than once. Leave out to color them all." },
                "color": s("The new color of the letters or the thing: a color name, #1f8a4c, rainbow, or cycle to keep going through all colors until the user says stop. original gives the old color back."),
                "background": s("The new color behind the words, or of the plain background in the area."),
                "from": s("With an area: only what has this color now changes, like blue or #2a6fdb."),
                "x": { "type": "number", "description": "The middle of the thing or area, in pixels from the latest screenshot. With find: the one closest to here." },
                "y": { "type": "number" },
                "w": { "type": "number", "description": "The width of the area, a little more than the thing itself." },
                "h": { "type": "number" }
            } } }
        }), &["changes"]),
        tool("remove", "Make anything on the user's screen disappear from view, in any app: words, a button, a picture, an ad, a whole part. What is around it fills the place. It stays gone while it scrolls; the file or page itself is not changed. To really delete a file, close a window or quit an app, use the other tools.", json!({
            "things": { "type": "array", "description": "One or more things.", "items": { "type": "object", "properties": {
                "find": s("The words to take away, exactly as they are on the screen; needs no screenshot. Leave out for anything else."),
                "part": s("Only these letters of the found words."),
                "nth": { "type": "integer", "description": "Which one, counted from the top, when the words are there more than once. Leave out for all." },
                "x": { "type": "number", "description": "The middle of the thing, in pixels from the latest screenshot." },
                "y": { "type": "number" },
                "w": { "type": "number", "description": "Its width, a little more than the thing itself." },
                "h": { "type": "number" }
            } } },
            "back": { "type": "boolean", "description": "true brings these things back." }
        }), &["things"]),
        tool("replace_text", "Make words on the user's screen say something else, in the same place, size and color, in any app. Finds them by itself, so it needs no screenshot. It lies over the screen; to change a document's own text, edit it in its app.", json!({
            "changes": { "type": "array", "description": "One or more changes.", "items": { "type": "object", "properties": {
                "find": s("The words that are there now, exactly as they are on the screen."),
                "with": s("What they should say."),
                "nth": { "type": "integer", "description": "Which one, counted from the top, when they are there more than once. Leave out for all." },
                "color": s("Another color for the new words.")
            }, "required": ["find", "with"] } }
        }), &["changes"]),
        tool("draw", &format!("Put anything on the user's screen: text, shapes, lines, arrows, emoji, pictures, a colored layer, moving things, a copy of a piece of the screen, or a live thing like a clock, a timer or a counter. It stays exactly where you put it. Write it as SVG elements without the svg tag, or as html for live things. The screen is {} by {}, the same pixels as screenshots. It stays above everything until you remove it, and clicks go through it.", mac::shot().0, mac::shot().1), json!({
            "name": s("A short name for it, like greeting. Drawing again under the same name replaces it, to move or change it; a new name adds to what is there."),
            "svg": s("Like <text x='640' y='420' font-size='90' font-weight='700' text-anchor='middle' fill='red'>Hello</text>. A picture file: <image href='~/Pictures/cat.jpg' x='100' y='100' width='300'/>. A copy of a piece of the screen, to show it bigger, blurred, turned or somewhere else: href='screen:x,y,width,height'. Movement: animate elements."),
            "html": s("Instead of svg, for something live: a small page with its own style and script, see-through unless you give it a background. It cannot reach the internet or be clicked. Needs x, y, w and h."),
            "x": { "type": "number", "description": "For html: its left edge." }, "y": { "type": "number", "description": "For html: its top edge." }, "w": { "type": "number" }, "h": { "type": "number" },
            "seconds": { "type": "number", "description": "Take it away after this long. Leave out to keep it." },
            "window": { "type": "boolean", "description": "true: it goes along with the window in front." }
        }), &["name"]),
        tool("clear_marks", "Take away what you drew, colored or pointed at on the screen: everything, or one drawing by its name.", json!({ "name": s("A drawing's name. Leave out for everything."), "window": { "type": "boolean", "description": "true: only in the window in front." } }), &[]),
        tool("cover", "Black out email addresses, phone, card and account numbers and the words you give, also what comes later, for when others look along.", json!({
            "on": { "type": "boolean", "description": "Default true." },
            "words": { "type": "array", "items": { "type": "string" }, "description": "Like their name or address, as written." }
        }), &[]),
        tool("style", "Change the colors of your own text card at the top of the screen, only when the user means your card or bubble. For a title, a word, a button or anything else on the screen use recolor. Give CSS colors, rainbow for all colors side by side, or cycle to keep going through all colors by itself until the user says stop: call it once, never again and again. 'default' puts back the usual white card with dark text.", json!({
            "background": s("Like #1f8a4c, white, rainbow or cycle."),
            "text": s("The text color, the same way.")
        }), &[]),
        // Goes along with every order, so it is kept short.
        tool("setting", "Change yourself, only when they ask: size of the letters in your replies (12 to 40, or x1.5), place of your logo, logo, where replies show, sounds when you start and stop listening, usage notices (late: from 80%), half: pause at half of the limit, focus: their typing field stays open, folder for files you make, speed of your cursor (slower and faster are one step), still: how long you wait after their hands, words per reply.", json!({
            "size": { "type": "string" }, "folder": { "type": "string" }, "place": { "enum": ["left", "middle", "right"] }, "logo": { "enum": ["shown", "hidden"] },
            "replies": { "enum": ["logo", "center"] }, "sounds": { "enum": ["on", "off"] }, "usage": { "enum": ["all", "late", "off"] }, "half": { "enum": ["on", "off"] },
            "focus": { "enum": ["off", "auto", "on"] }, "speed": { "enum": ["slower", "faster", "deliberate", "balanced", "fast"] }, "still": { "enum": ["short", "usual", "long"] }, "words": { "enum": ["9", "15", "25"] }
        }), &[]),
        tool("window", "Move, resize, hide or close the windows of any app, at once. Coordinates and sizes are pixels like in screenshots.", json!({
            "do": { "type": "string", "enum": ["list", "front", "hide", "show", "minimize", "restore", "close", "fullscreen", "fill", "left", "right", "top", "bottom", "top_left", "top_right", "bottom_left", "bottom_right", "beside", "center", "place"], "description": "left, right, top and bottom take that half of the screen, top_left and the like a quarter; beside puts app left and with right of each other; fill takes all of it; place uses x, y, w and h. list tells which windows there are." },
            "app": s("The app's name. Leave out for the window in front. * with hide or minimize clears all windows away, and with show brings the hidden ones back."),
            "title": s("Part of the window's title, when the app has several."),
            "with": s("For beside: the app for the right half. When both are the same app, its two newest windows."),
            "x": { "type": "number", "description": "Left edge." }, "y": { "type": "number", "description": "Top edge." }, "w": { "type": "number" }, "h": { "type": "number" }
        }), &["do"]),
        tool("filter", "Change the colors of the whole screen, live, everything on it: invert, dim, brighten, tint, contrast, or off. focus darkens all but the window in front, wherever that is; amount 0 ends it.", json!({
            "kind": { "type": "string", "enum": ["invert", "dim", "brighten", "tint", "contrast", "focus", "off"] },
            "color": s("For tint, like orange or #ff8800."),
            "amount": { "type": "number", "description": "How strong, 0 to 95." }
        }), &["kind"]),
        tool("repeat", "Do the same steps over and over by itself, like clicking, scrolling or refreshing, until the user says stop. Call it once: it goes on without you. Not for telling the user things, and not for rounds where you must look and decide each time: do one round and end, then you are asked for the next.", json!({
            "steps": { "type": "array", "description": "What to do each round, in order.", "items": { "type": "object", "properties": {
                "tool": { "type": "string", "enum": hand::CAN },
                "args": { "type": "object", "description": "The same as for that tool." }
            }, "required": ["tool", "args"] } },
            "every": { "type": "number", "description": "Seconds between rounds. Default 1." },
            "times": { "type": "integer", "description": "How many rounds. Leave out to go on until told to stop." },
            "seconds": { "type": "number", "description": "Instead of times." }
        }), &["steps"]),
        tool("recall", "Find back what the user said and what you said or did, ever since they first used you. Instant. For anything from before that you do not see here.", json!({
            "words": s("Words that were likely said about it: names and things, not a whole question. Other words when the first find nothing."),
            "day": s("YYYY-MM-DD: only that day. Without words it gives all of that day.")
        }), &[]),
        tool("remember", "Keep something about the user for good, or forget it. Lasting things they mention you note by yourself later on, so use this only when they ask you to remember, correct or forget something, or tell you how you are to do things from now on. They get to see that it was kept, so write nothing about it.", json!({
            "facts": { "type": "array", "items": { "type": "string" }, "description": "Each one short whole sentence, like: Their sister is called Leah. Never call them by their name. With real dates instead of tomorrow, and with what they mean instead of this or it." },
            "forget": { "type": "array", "items": { "type": "string" }, "description": "Words of each thing to forget, or that a new fact replaces." },
            "list": { "type": "boolean", "description": "true shows them all you know about them." }
        }), &[]),
        tool("later", "Plan something for another moment: do it then, or tell the user then, like a reminder, a timer or an alarm. The moment is a time, or something that happens on the Mac. It happens without you; an order is done by you then, from nothing but say.", json!({
            "do": { "type": "string", "enum": ["add", "list", "cancel"], "description": "Default add." },
            "say": s("The order to do then, complete by itself: names, apps and texts written out. Or, with tell, the words to show."),
            "tell": { "type": "boolean", "description": "true only tells the user, as a card with a sound." },
            "in": { "type": "number", "description": "Seconds from now." },
            "at": s("HH:MM on a 24-hour clock: the next time it is that late."),
            "date": s("With at: YYYY-MM-DD."),
            "days": { "type": "array", "items": { "type": "string" }, "description": "With at, to come back every week: names of weekdays, or day, weekday or weekend." },
            "every": { "type": "number", "description": "Seconds between, to come back over and over." },
            "event": { "type": "string", "enum": ["shows", "gone", "download", "done", "opens", "closes", "sound", "word", "quiet"], "description": "Instead of a time: words come on the screen, words leave it, a download is done, an app is done with what it is working on, like an answer, an export or an upload, an app opens, an app closes, the microphone hears a sound, they say a word, or it has been quiet." },
            "what": s("With event: those exact words, the app, the sound (snap, clap, whistle, knock, doorbell, dog and so on), the word, or the seconds of quiet."),
            "again": { "type": "boolean", "description": "With event: every time, not only the first." },
            "turns": { "type": "array", "items": { "type": "string" }, "description": "Instead of say: orders that take turns, one each time." },
            "times": { "type": "integer", "description": "At most this often." },
            "until": s("HH:MM, when it ends."),
            "kind": { "type": "string", "enum": ["tally"], "description": "Only counts that sound or word, on a card." },
            "which": s("For cancel: words of the one to cancel, all, or reminders, timers or alarms. Leave out for the last one.")
        }), &[]),
        tool("notes", "A card with lines to tick that stays on top. Only for a sticky note, note card or checklist.", json!({
            "do": { "type": "string", "enum": ["add", "check", "uncheck", "remove", "clear", "show", "hide", "list"] },
            "text": s("A line, or words of it."),
            "items": { "type": "array", "items": { "type": "string" }, "description": "Several lines." }
        }), &["do"]),
        tool("look_at", "See pictures that are files: one, or a folder of them at a glance.", json!({
            "path": s("The picture or folder."),
            "page": { "type": "integer", "description": "The next two dozen of a folder." }
        }), &["path"]),
        tool("captions", "Live captions of what the Mac plays, for a video or call without its own.", json!({
            "on": { "type": "boolean", "description": "Default true." },
            "into": s("Another language."),
            "save": { "type": "boolean", "description": "true keeps the text." }
        }), &[]),
        tool("photo", "Take a photo with the camera, only when they ask for one.", json!({
            "wait": { "type": "number", "description": "Seconds to count down." }
        }), &[]),
        tool("aside", "Long work beside everything else; they hear when it is done. Only when they say in the background, while I work, ask both, or name Claude Code or Codex for a job.", json!({
            "do": { "type": "string", "enum": ["research", "both", "claude_code", "codex"], "description": "research writes a report from the web, both asks Claude and ChatGPT." },
            "what": s("Complete by itself."),
            "folder": s("For a job.")
        }), &["do", "what"]),
        tool("command", "The user's own words for an order: once saved, saying only those words does it.", json!({
            "do": { "type": "string", "enum": ["save", "forget", "list"] },
            "name": s("The words they will say, at most six."),
            "say": s("The whole order those words stand for, complete by itself.")
        }), &["do"]),
        tool("layout", "Remember where all windows are, and put them back later, opening apps that were closed since.", json!({
            "do": { "type": "string", "enum": ["save", "restore", "forget", "list"] },
            "name": s("The user's name for it, like work. Leave out for the last one used.")
        }), &["do"]),
        tool("clipboard", "What the user copied before, texts they saved under a name, and copying a file or text that cannot be selected.", json!({
            "do": { "type": "string", "enum": ["list", "paste", "copy_screen", "copy_file", "save", "saved", "forget", "remember"], "description": "paste puts text where the text cursor is: text, a saved text by name, or an earlier copy by n or find. copy_screen copies the text in the window in front, or in the area. copy_file copies a file itself, to paste it somewhere. save keeps text, or else what they selected, under name; saved lists those, forget drops one. remember starts keeping what they copy, or with on false stops and forgets; only when they ask." },
            "text": s("For paste and save. A new line in it does not press Return."),
            "name": s("For save, paste and forget: the user's name for the text."),
            "path": s("For copy_file: the full path."),
            "n": { "type": "integer", "description": "For paste: 1 is the last thing copied, 2 the one before." },
            "find": s("For paste, instead of n: words that are in it."),
            "on": { "type": "boolean" },
            "x": { "type": "number", "description": "For copy_screen: the middle of the area, in pixels from the latest screenshot." }, "y": { "type": "number" }, "w": { "type": "number" }, "h": { "type": "number" }
        }), &["do"]),
        tool("dictate", "Type everything the user says from now on, word for word, where the text cursor is, until they say stop dictating. Only when they want to dictate.", json!({ "on": { "type": "boolean" } }), &["on"])
    ]);
    all.as_array_mut().into_iter().for_each(|a| a.extend(extra::tools()));
    #[cfg(windows)]
    all.as_array_mut().into_iter().for_each(|a| a.retain(|t| t["name"] != "applescript"));
    let names: Vec<String> = all.as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).filter(|n| !crate::plan::NOT.contains(n)).map(String::from).collect();
    let plan = tool("do", "Do several steps in one go, in order: the way to do anything that takes more than one action. Put in every step you already know. Each starts once the one before it is done and what it needs is there, also when a page or an app still has to load, so never add waiting or looking. It stops at the first step that does not work, was not ordered or finds something else on its spot. You get what came of each step and what is on the screen after it.", json!({
        "steps": { "type": "array", "items": { "anyOf": [
            { "type": "string", "description": "The short way, always when it can: open APP, URL OR PATH · click NAME OR NUMBER · fill FIELD = TEXT, which clicks that field and types in it · type TEXT · press KEYS" },
            { "type": "object", "description": "Any other tool, or more args.", "properties": {
                "tool": { "type": "string", "enum": names },
                "args": { "type": "object", "description": "The same as for that tool." }
            }, "required": ["tool", "args"] }
        ] } }
    }), &["steps"]);
    all.as_array_mut().into_iter().for_each(|a| a.insert(0, plan.clone()));
    if mind {
        all.as_array_mut().into_iter().for_each(|a| a.retain(|t| t["name"].as_str().is_some_and(|n| MIND.contains(&n))));
    }
    all
}

static LAST: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

// The AI sometimes sends the same action twice in a row; a second "reopen tab" or the same text typed again would be a real mistake.
// Scrolling and pointing again are normal, and so is any action repeated after looking at the screen in between.
fn repeated(name: &str, a: &Value) -> bool {
    let mut last = lock(&LAST);
    let scrolls = name == "do" && a["steps"].as_array().is_some_and(|s| s.iter().all(|s| s["tool"] == "scroll"));
    if scrolls || matches!(name, "scroll" | "move_mouse") || name == "browser" && ["read", "scroll", "back", "forward"].contains(&a["do"].as_str().unwrap_or("")) {
        *last = None;
        return false;
    }
    let key = format!("{name} {a}");
    let again = last.as_ref().is_some_and(|(k, t)| *k == key && t.elapsed() < Duration::from_millis(2500));
    *last = Some((key, std::time::Instant::now()));
    again
}

// Width and height from a PNG's header.
fn png_size(d: &[u8]) -> Option<(u32, u32)> {
    let n = |i: usize| Some(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?));
    (d.get(1..4) == Some(b"PNG")).then_some(())?;
    Some((n(16)?, n(20)?))
}

const NO_FACE: &str = "No face was found on the screen.";

fn close_up((x, y): (f64, f64)) -> String {
    format!("Close-up of the face {:.0}% from the left and {:.0}% from the top of the screen, only for looking:", x * 100.0, y * 100.0)
}

fn see(a: &Value) -> Result<Value, String> {
    if fake_screen().is_none() {
        match hand::ask(json!({ "see": a })) {
            Some(r) if r["ok"] == true => {
                let said = |t: String| json!({ "type": "text", "text": t });
                let mut all = vec![json!({ "type": "image", "data": r["data"], "mimeType": "image/jpeg" }), said(r["said"].as_str().unwrap_or("").into())];
                for f in r["faces"].as_array().into_iter().flatten() {
                    all.push(said(close_up((f["x"].as_f64().unwrap_or(0.0), f["y"].as_f64().unwrap_or(0.0)))));
                    all.push(json!({ "type": "image", "data": f["data"], "mimeType": "image/jpeg" }));
                }
                if a["faces"] == true && all.len() == 2 {
                    all.push(said(NO_FACE.into()));
                }
                return Ok(Value::Array(all));
            }
            Some(r) if r["stop"] == true => return Err("Stopped: the user stopped Dive".into()),
            _ => {}
        }
    }
    let wait = a["wait"].as_f64().unwrap_or(0.0).clamp(0.0, 5.0);
    // The real screen is looked at as soon as it is still.
    let until = Instant::now() + Duration::from_secs_f64(wait * 0.3);
    while Instant::now() < until {
        if taken_back() {
            return Err("Stopped: the user stopped Dive".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // A picture file stands in for the screen, so what the AI clicks on can be checked without touching the Mac.
    let faces = a["faces"] == true;
    if let (Some(f), Some(x), Some(y), Some(w), Some(h)) = (fake_screen(), a["x"].as_f64(), a["y"].as_f64(), a["w"].as_f64(), a["h"].as_f64()) {
        let part = crate::ink::Picture::open(Path::new(&f)).and_then(|p| p.part(crate::face::Rect { x: x - w / 2.0, y: y - h / 2.0, w, h })).and_then(|p| crate::view::closer(&p)).ok_or("There is no such part")?;
        return Ok(json!([{ "type": "image", "data": crate::engine::b64(&part), "mimeType": "image/jpeg" }, { "type": "text", "text": crate::view::PART }]));
    }
    let (data, text, kind, found) = match fake_screen() {
        Some(f) => {
            let d = std::fs::read(&f).map_err(|e| e.to_string())?;
            let (w, h) = png_size(&d).unwrap_or((1280, 800));
            (d, format!("The screen, {w}x{h} pixels. The mouse is at {},{}. Use these pixels for click, drag, scroll and move_mouse.", w / 2, h / 2), "image/png", if faces { close_ups(Path::new(&f), &std::env::temp_dir()) } else { Vec::new() })
        }
        None => {
            let (d, t, found) = mac::screenshot(faces)?;
            (d, t, "image/jpeg", found)
        }
    };
    let mut all = vec![json!({ "type": "image", "data": crate::engine::b64(&data), "mimeType": kind }), json!({ "type": "text", "text": text })];
    for f in found {
        if let Ok(d) = std::fs::read(&f.file) {
            all.push(json!({ "type": "text", "text": close_up(f.at) }));
            all.push(json!({ "type": "image", "data": crate::engine::b64(&d), "mimeType": "image/jpeg" }));
        }
        let _ = std::fs::remove_file(&f.file);
    }
    if faces && all.len() == 2 {
        all.push(json!({ "type": "text", "text": NO_FACE }));
    }
    Ok(Value::Array(all))
}

// Pictures, and what is said about them.
fn look(name: &str, a: &Value) -> Result<Value, String> {
    if name == "screenshot" {
        return see(a);
    }
    if name == "look_at" {
        let (jpegs, said) = crate::skim::look(a)?;
        let pictures = jpegs.iter().map(|j| json!({ "type": "image", "data": crate::engine::b64(j), "mimeType": "image/jpeg" }));
        return Ok(pictures.chain([json!({ "type": "text", "text": said })]).collect());
    }
    if name == "film" {
        ready(None, name, a)?;
        let (said, data) = if dry() { (extra::pretend(name, a), String::new()) } else { crate::film::look(a)? };
        let picture = (!data.is_empty()).then(|| json!({ "type": "image", "data": data, "mimeType": "image/jpeg" }));
        return Ok(picture.into_iter().chain([json!({ "type": "text", "text": said })]).collect());
    }
    match hand::ask(json!({ "watch": a })) {
        Some(r) if r["ok"] == true => {
            let pictures = r["pictures"].as_array().into_iter().flatten().map(|d| json!({ "type": "image", "data": d, "mimeType": "image/jpeg" }));
            Ok(pictures.chain([json!({ "type": "text", "text": r["said"] })]).collect())
        }
        Some(r) => Err(r["error"].as_str().unwrap_or("Could not look").into()),
        None => Err("Dive is not running".into()),
    }
}

fn pictured(name: &str, a: &Value) -> bool {
    matches!(name, "screenshot" | "watch" | "look_at") || name == "film" && a["do"] == "look"
}

// The same for the AI that writes everything down: what to tell it, and the pictures in the form it takes them.
pub fn looked(name: &str, a: &Value) -> Result<(String, Vec<Value>), String> {
    if !pictured(name, a) {
        return call(name, a).map(|t| (t, Vec::new()));
    }
    let (said, pictures): (Vec<Value>, Vec<Value>) = look(name, a)?.as_array().cloned().unwrap_or_default().into_iter().partition(|p| p["type"] == "text");
    let pictures = pictures.iter().map(|p| json!({ "type": "image", "source": { "type": "base64", "media_type": p["mimeType"], "data": p["data"] } })).collect();
    Ok((said.iter().filter_map(|t| t["text"].as_str()).collect::<Vec<_>>().join("\n"), pictures))
}

// What it can do besides the steps with a short form. Given as calls, it often began with one that did nothing, and that took a second or more.
// For a step that was not written the way it can be read.
pub fn spell(name: &str) -> Option<String> {
    let all = tools(false);
    let args = &all.as_array()?.iter().find(|t| t["name"] == name)?["inputSchema"]["properties"];
    Some(format!("Not done: write this step as JSON, on one line: > {{\"tool\":\"{name}\",\"args\":{{…}}}}, with these args: {args}"))
}

// Whether this could be what a tool asks for.
fn fits(schema: &Value, v: &Value) -> bool {
    let has = |k: &str| schema["properties"][k].is_object();
    match v {
        Value::Object(o) if schema["properties"].is_object() => o.iter().all(|(k, v)| has(k) && fits(&schema["properties"][k], v)) && schema["required"].as_array().into_iter().flatten().all(|k| !v[k.as_str().unwrap_or("")].is_null()),
        Value::Array(a) => a.iter().all(|v| fits(&schema["items"], v)),
        Value::Number(_) => schema["type"] != "boolean",
        Value::String(_) => schema["enum"].as_array().is_none_or(|all| all.contains(v)),
        _ => true,
    }
}

// The one tool these can be for, when its name was left out.
pub fn meant(args: &Value) -> Option<String> {
    let all = plain_tools(false);
    let mut fit = all.as_array()?.iter().filter(|t| args.as_object().is_some_and(|a| !a.is_empty()) && fits(&t["inputSchema"], args));
    let one = fit.next()?["name"].as_str()?.to_string();
    // Not on a guess what types, presses keys or runs something.
    (fit.next().is_none() && !["type_text", "press_keys", "shell", "applescript"].contains(&&one[..])).then_some(one)
}

pub fn more() -> String {
    let all = tools(false);
    let more = all.as_array().into_iter().flatten().filter(|t| !SHORT.contains(&t["name"].as_str().unwrap_or("")));
    let all = more.map(|t| match extra::BRIEF.iter().find(|b| t["name"] == b.0) {
        Some((name, what)) => json!({ "tool": name, "what": what }),
        None => json!({ "tool": t["name"], "what": t["description"], "args": t["inputSchema"]["properties"] }),
    }.to_string()).collect::<Vec<_>>().join("\n");
    // This one gets a list with every order about the window.
    all.replace(BEFORE_CLICKS, "Only for what no list of the window tells: how something looks, or something that is not in it. Not before clicking something that is in the list, and not to check a step that worked.")
}

fn num(a: &Value, k: &str) -> Result<f64, String> {
    a[k].as_f64().ok_or(format!("Give {k} in pixels from the screenshot"))
}

// Before Dive's hand moves, its cursor glides to the spot, once the user's own hands are still. Without the app around, it just acts.
// Dive's app decides whether the user ordered it; without its yes nothing happens. Returns the words on what is there.
fn ready(hands: Option<Option<(f64, f64)>>, name: &str, a: &Value) -> Result<Value, String> {
    let ask = match hands {
        Some(at) => json!({ "go": at.map(|(x, y)| json!(<[f64; 2]>::from(mac::to_points(x, y)))), "tool": name, "args": a }),
        None => json!({ "may": name, "args": a }),
    };
    answered(ask)
}

fn answered(ask: Value) -> Result<Value, String> {
    match hand::ask(ask) {
        Some(r) if r["ok"] == true => Ok(r),
        Some(r) if r["stop"] == true => Err("Stopped: the user stopped Dive".into()),
        Some(r) => Err(r["no"].as_str().unwrap_or("Not allowed").to_string()),
        None => Err("Dive itself is not running, so nothing was done".into()),
    }
}

// Trying things out with a picture for a screen: the user's words come from a file, and what is under the pointer from the picture.
fn rehearse(name: &str, a: &Value, screen: &str) -> Result<(), String> {
    crate::private::guards(name, a["script"].as_str().or(a["command"].as_str()).or(a["keys"].as_str()).unwrap_or(""))?;
    let mut orders = crate::gate::Orders::default();
    let said = std::env::var("DIVE_SAID").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    for line in said.lines() {
        match line.strip_prefix("DIVE: ") {
            Some(d) => orders.said(d),
            None => orders.hear(line, false),
        }
    }
    let under = written_there(name, a, screen);
    let focus = crate::gate::Focus { app: front(), ..Default::default() };
    match crate::gate::action(name, a, &under, &focus)? {
        Some((kind, _)) => orders.may_in(kind, crate::gate::mails(name, a, &focus)).and_then(|()| orders.may_all(extra::heap(name, a))),
        None => Ok(()),
    }
}

fn written_there(name: &str, a: &Value, screen: &str) -> Vec<String> {
    let spot = a["x"].as_f64().zip(a["y"].as_f64()).filter(|_| name == "click");
    spot.zip(crate::ink::Picture::open(Path::new(screen))).map_or(Vec::new(), |((x, y), p)| {
        let k = p.w as f64 / f64::from(png_size(&std::fs::read(screen).unwrap_or_default()).map_or(1, |s| s.0));
        crate::ax::near(&crate::ink::words(&p, false), (x * k, y * k))
    })
}

fn done(at: Option<(f64, f64)>, tap: bool, typed: Option<&str>) -> Option<Value> {
    let did = at.map(|(x, y)| json!(<[f64; 2]>::from(mac::to_points(x, y))));
    hand::ask(json!({ "did": did, "tap": tap, "typed": typed }))
}

// A drawing, sent in screen points: circles and boxes by their corner and size, points and arrows by their target.
fn mark(a: &Value) -> Result<Value, String> {
    let kind = match a["kind"].as_str().unwrap_or("circle") {
        k @ ("circle" | "box" | "point" | "arrow" | "underline") => k,
        other => return Err(format!("Unknown kind {other}: use circle, box, underline, point or arrow")),
    };
    if let Some(words) = a["words"].as_str().map(str::trim).filter(|w| !w.is_empty()) {
        return Ok(json!({ "kind": kind, "words": words, "nth": a["nth"], "text": a["text"] }));
    }
    let (x, y) = mac::to_points(num(a, "x")?, num(a, "y")?);
    let k = mac::scale();
    let size = |key: &str, d: f64| a[key].as_f64().filter(|v| *v > 0.0).unwrap_or(d).min(4000.0) * k;
    let (w, h) = (size("w", 44.0), size("h", 32.0));
    let text: String = a["text"].as_str().unwrap_or("").trim().chars().take(140).collect();
    Ok(match kind {
        "circle" | "box" | "underline" => json!({ "kind": kind, "x": x - w / 2.0, "y": y - h / 2.0, "w": w, "h": h, "text": text }),
        _ => json!({ "kind": kind, "x": x, "y": y, "text": text }),
    })
}

fn colors(a: &Value) -> (String, String) {
    let c = |k: &str| a[k].as_str().map(str::trim).filter(|v| !v.eq_ignore_ascii_case("default")).unwrap_or("").to_string();
    let word = |v: String| if ["rainbow", "cycle"].iter().any(|w| v.eq_ignore_ascii_case(w)) { v.to_lowercase() } else { v };
    (word(c("background")), word(c("text")))
}

// For rehearsals: the app in front, or a file that says which one it is by now.
pub fn front() -> String {
    let app = std::env::var("DIVE_FRONT").unwrap_or_default();
    if Path::new(&app).is_absolute() { std::fs::read_to_string(&app).unwrap_or_default() } else { app }
}

pub fn dry() -> bool {
    std::env::var_os("DIVE_DRY_RUN").is_some()
}

// Taking away and rewriting go the same way as coloring.
fn changes(name: &str, a: &Value) -> Value {
    if name != "remove" {
        return a["changes"].clone();
    }
    let mut all = a["things"].clone();
    for t in all.as_array_mut().into_iter().flatten().filter(|t| t.is_object()) {
        if a["back"] == true {
            t["color"] = json!("original");
        } else {
            t["gone"] = json!(true);
        }
    }
    all
}

// A picture file that stands in for the screen while trying things out.
fn fake_screen() -> Option<String> {
    fake(crate::watch::Kind::Screen)
}

pub fn fake(k: crate::watch::Kind) -> Option<String> {
    std::env::var(if k == crate::watch::Kind::Screen { "DIVE_FAKE_SCREEN" } else { "DIVE_FAKE_CAMERA" }).ok().filter(|_| dry())
}

// Drawing on the screen changes nothing on the Mac, so it happens for real even in a dry run, unless a picture stands in for the screen.
fn screen_layer(name: &str, a: &Value) -> Option<Result<String, String>> {
    let msg = match name {
        "show" => match mark(a) {
            Ok(m) => json!({ "show": m }),
            Err(e) => return Some(Err(e)),
        },
        "recolor" | "remove" | "replace_text" => json!({ "recolor": changes(name, a) }),
        "draw" => json!({ "draw": a }),
        "clear_marks" => json!({ "clear": true, "name": a["name"], "window": a["window"] }),
        "cover" => json!({ "cover": a }),
        "window" => json!({ "window": a }),
        "import_files" => json!({ "pick": a }),
        "filter" => json!({ "filter": a }),
        "repeat" => json!({ "repeat": a }),
        "later" | "command" | "layout" | "clipboard" | "dictate" | "remember" | "notes" | "photo" | "aside" | "captions" | "setting" => json!({ name: a }),
        _ if extra::in_app(name, a) => json!({ "more": name, "args": a }),
        "style" => {
            let (bg, fg) = colors(a);
            // Unlike a drawing, this is saved in the user's settings.
            if dry() {
                return Some(Ok("Card colors changed".into()));
            }
            json!({ "style": { "bg": bg, "fg": fg } })
        }
        _ => return None,
    };
    if let Some(f) = fake_screen().filter(|_| !["later", "command", "layout", "clipboard", "dictate", "remember", "notes", "photo", "aside", "captions", "setting"].contains(&name)) {
        return Some(match name {
            "recolor" | "remove" | "replace_text" => paint::try_recolor(Path::new(&f), &changes(name, a)),
            "draw" if a["html"].as_str().is_some_and(|h| !h.is_empty()) => paint::widget(a["html"].as_str().unwrap_or(""), a).map(|_| format!("Drawn. {}", paint::UNSEEN)),
            "import_files" => crate::pick::files(a).map(|all| format!("Put in {} files", all.len())),
            "draw" => paint::drawing(a["svg"].as_str().unwrap_or("")).map(|_| format!("Drawn. {}", paint::UNSEEN)),
            _ => Ok("Done".into()),
        });
    }
    Some(match hand::ask(msg) {
        Some(r) if r["ok"] == true => Ok(match name {
            "show" => "Shown on the screen".into(),
            "style" => "Card colors changed".into(),
            _ => r["said"].as_str().unwrap_or("Cleared").to_string(),
        }),
        Some(r) => Err(r["error"].as_str().unwrap_or("Could not do that").to_string()),
        None if dry() => Ok(format!("{name} done")),
        None => Err("Dive's screen layer is not running".into()),
    })
}

const TWICE: &str = "Already done a moment ago, so it was not repeated";
pub const THERE: &str = ", and it is there";
pub const ELSE: &str = "but that field now ends with";

fn call(name: &str, a: &Value) -> Result<String, String> {
    if name == "look_up" {
        return crate::web::look_up(a);
    }
    if name == "recall" {
        return crate::memory::find(&crate::engine::own_dir(), a);
    }
    if repeated(name, a) {
        return Ok(TWICE.into());
    }
    step(name, a)
}

#[cfg(target_os = "macos")]
pub fn switch_tab(a: &Value, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    ready(None, "tabs", a)?;
    crate::tabs::switch(a["app"].as_str().unwrap_or_default(), a["to"].as_str().unwrap_or_default(), cancelled)
}

// One action, with everything that is asked and checked right before it.
fn idle(script: &str) -> bool {
    let s = script.trim().to_lowercase();
    let rest = s.strip_prefix("return").unwrap_or(&s).trim();
    ["", "delay 0", "true", "false"].contains(&rest) || rest.len() > 1 && rest.starts_with('"') && rest.ends_with('"') && !rest[1..rest.len() - 1].contains(['"', '&', '\n'])
}

pub fn step(name: &str, a: &Value) -> Result<String, String> {
    // Found first, so no file window opens for files that are not there.
    if name == "import_files" && a["x"].is_number() && a["y"].is_number() {
        crate::pick::files(a)?;
        step("click", &json!({ "x": a["x"], "y": a["y"], "on": a["on"].as_str().unwrap_or("Import") }))?;
    }
    if let Some(r) = screen_layer(name, a) {
        return r;
    }
    // Claude sometimes calls one before its first step, and each costs a round of about a second.
    if name == "applescript" && a["script"].as_str().is_some_and(idle) {
        return Err("That script does nothing, and the user waited a second for it. Never run one like that again: begin with the first step itself".into());
    }
    if name == "wait_for_change" {
        return if dry() { Ok("Something on the screen changed".into()) } else { answered(json!({ "wait": a["seconds"] })).map(|r| r["said"].as_str().unwrap_or("").into()) };
    }
    // Every line begins with a press, so each is asked and checked like one of its own.
    if let Some(path) = a["path"].as_str().filter(|_| name == "drag") {
        let all = mac::strokes(path)?;
        for (i, l) in all.iter().enumerate() {
            step(name, &json!({ "x": l[0].0, "y": l[0].1, "line": l, "next": i > 0, "button": a["button"], "keys": a["keys"] }))?;
        }
        return Ok(format!("Drew {} lines", all.len()));
    }
    let before = a;
    let mut a = a.clone();
    if name == "click" {
        a["found"] = json!(false);
        if a["n"].is_number() || !a["x"].is_number() || !a["y"].is_number() {
            let r = answered(json!({ "find": a }))?;
            (a["x"], a["y"], a["on"], a["found"]) = (r["x"].clone(), r["y"].clone(), r["on"].clone(), json!(true));
        }
    }
    let a = &a;
    let at = a["x"].as_f64().zip(a["y"].as_f64());
    let hands = match name {
        "click" | "move_mouse" | "drag" | "scroll" => Some(at),
        "type_text" | "press_keys" => Some(None),
        _ => None,
    };
    #[cfg(target_os = "macos")]
    if dry() && name == "tabs" && a["exact"] == true {
        #[cfg(test)]
        if let Some(result) = crate::tabs::fixture(a) {
            return result;
        }
        return Err("No browser adapter in this rehearsal.".into());
    }
    let ready = match fake_screen() {
        Some(f) if std::env::var_os("DIVE_SAID").is_some() => rehearse(name, a, &f).map(|()| Value::Null)?,
        Some(f) => answered(json!({ "may": name, "args": a, "under": written_there(name, a, &f) }))?,
        None => ready(hands, name, a)?,
    };
    if ready["moved"] == true {
        return step(name, before);
    }
    if taken_back() {
        return Err("Stopped: the user stopped Dive".into());
    }
    let there = ready["there"].as_str().unwrap_or("");
    let did = if ready["pressed"] == true { Ok(format!("Clicked at {:.0},{:.0}", num(a, "x")?, num(a, "y")?)) } else { act(name, a) };
    let r = did.map(|said| if there.is_empty() || name != "click" { said } else { format!("{said}, on \"{}\"", there.chars().take(60).collect::<String>()) });
    if let Some(spot) = hands.filter(|_| fake_screen().is_none()) {
        let typed = a["text"].as_str().filter(|_| name == "type_text" && r.is_ok());
        let after = done(spot, name == "click" && r.is_ok(), typed).unwrap_or_default();
        return r.map(|said| match after["holds"].as_bool() {
            Some(true) => format!("{said}{THERE}"),
            Some(false) => format!("{said}, {ELSE} \"{}\". Look before you go on", after["there"].as_str().unwrap_or("")),
            None => said,
        });
    }
    r
}

// Whether two readings of a window show the same part of it. A clock or a slip in the reading makes no difference.
fn same_view(a: &Value, b: &Value) -> bool {
    let all = |v: &Value| v.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(String::from)).collect::<std::collections::HashSet<_>>();
    let (a, b) = (all(a), all(b));
    a.intersection(&b).count() * 20 >= a.len().max(b.len()) * 19
}

// Reads the window after every part of the way. Where nothing new comes into view, the page ends.
fn scroll_to(words: &str, a: &Value) -> Result<String, String> {
    let mut last = Value::Null;
    for _ in 0..60 {
        let r = answered(json!({ "seen": words }))?;
        if r["x"].is_number() {
            return Ok(format!("Scrolled to \"{words}\", which is at {},{} now", r["x"], r["y"]));
        }
        if taken_back() {
            return Err("Stopped: the user stopped Dive".into());
        }
        if last.is_array() && same_view(&r["view"], &last) {
            return Err(format!("\"{words}\" is not there: the page ends here"));
        }
        last = r["view"].clone();
        let steps = (r["tall"].as_f64().unwrap_or(800.0) * 0.6 / 40.0).ceil() as i64;
        let at = a["x"].as_f64().zip(a["y"].as_f64()).or_else(|| r["middle"][0].as_f64().zip(r["middle"][1].as_f64()));
        mac::scroll(at, if a["down"].as_i64().unwrap_or(1) < 0 { -steps } else { steps }, 0)?;
    }
    Err(format!("\"{words}\" did not come into view after a long way"))
}

pub fn act(name: &str, a: &Value) -> Result<String, String> {
    // For measuring what the AI does without anything happening on the Mac.
    if dry() {
        let f = |k: &str| a[k].as_str().unwrap_or("").to_string();
        let at = |x: &str, y: &str| format!("{},{}", a[x].as_f64().unwrap_or(-1.0).round(), a[y].as_f64().unwrap_or(-1.0).round());
        return Ok(match name {
            "click" if a["button"] == "right" => format!("Right-clicked at {}", at("x", "y")),
            "click" if a["clicks"].as_i64().unwrap_or(1) >= 2 => format!("Double-clicked at {}", at("x", "y")),
            "click" => format!("Clicked at {}", at("x", "y")),
            "move_mouse" => format!("Moved the mouse to {}", at("x", "y")),
            "drag" => format!("Dragged from {} to {}", at("x", "y"), at("to_x", "to_y")),
            "scroll" if !f("to").is_empty() => format!("Scrolled to \"{}\"", f("to")),
            "scroll" => format!("Scrolled down {}", a["down"].as_i64().unwrap_or(0)),
            "shell" => mac::dangerous(&f("command")).map_or_else(|| "Done, no output".to_string(), |why| format!("Refused: {why}")),
            "applescript" => "Done".into(),
            "open" if !f("app").is_empty() => format!("Opened {}", f("app")),
            "open" if !f("url").is_empty() => format!("Opened {}", crate::web::address(&f("url")).map(|_| f("url")).ok_or(crate::web::ONLY)?),
            "open" if !f("search").is_empty() => format!("Searched the web for {}", f("search")),
            "open" if !f("settings").is_empty() => format!("Opened {} settings", f("settings")),
            "open" => format!("Opened {}", f("path")),
            "browser" => format!("Did {} out of sight; your own browser is empty in this trial", f("do")),
            "quit_app" => format!("Quit {}", f("app")),
            "volume" if a["mute"].is_boolean() => format!("Mute: {}", a["mute"]),
            "volume" => a["by"].as_i64().map_or_else(|| format!("Volume set to {}", a["level"]), |by| format!("Volume changed by {by}")),
            "type_text" => "Typed it".into(),
            "press_keys" if a["down"].is_boolean() => format!("Keys down: {}", a["down"]),
            "press_keys" if a["seconds"].is_number() => format!("Held {} for {} s", f("keys"), a["seconds"]),
            "press_keys" if a["times"].as_u64().is_some_and(|n| n > 1) => format!("Pressed {} {} times", f("keys"), a["times"]),
            "press_keys" => format!("Pressed {}", f("keys")),
            "media" => format!("Spotify: {}", f("action")),
            n if extra::NAMES.contains(&n) => extra::pretend(n, a),
            _ => format!("Ran {}", f("name")),
        });
    }
    let s = |k: &str| a[k].as_str().map(str::trim).filter(|v| !v.is_empty());
    match name {
        "open" => {
            if let Some(v) = s("app") {
                mac::open_app(v)
            } else if let Some(v) = s("path") {
                mac::open_path(v, s("with"))
            } else if let Some(v) = s("url") {
                crate::web::open(v, s("with"))
            } else if let Some(v) = s("search") {
                crate::web::open(&crate::web::searching(v), s("with"))
            } else if let Some(v) = s("settings") {
                mac::settings(v)
            } else {
                Err("Give one of app, path, url, search or settings".into())
            }
        }
        "browser" => crate::web::ask(a.clone()),
        "quit_app" => mac::quit_app(s("app").ok_or("Which app?")?),
        "volume" => mac::volume(a["level"].as_i64(), a["by"].as_i64(), a["mute"].as_bool()),
        "type_text" => mac::type_text(a["text"].as_str().ok_or("What should be typed?")?),
        "press_keys" => {
            if a["down"] == false {
                return Ok(if mac::let_go() { "Let go of the keys" } else { "No keys were held down" }.into());
            }
            let keys = s("keys").ok_or("Which keys?")?;
            if a["down"] == true {
                return mac::keep_down(keys);
            }
            a["seconds"].as_f64().map_or_else(|| mac::press_keys(keys, a["times"].as_u64().unwrap_or(1)), |secs| mac::hold_keys(keys, secs))
        }
        "click" => mac::click(num(a, "x")?, num(a, "y")?, s("button").unwrap_or("left"), a["clicks"].as_i64().unwrap_or(1), s("keys").unwrap_or(""), a["hold"].as_f64().unwrap_or(0.0)),
        "move_mouse" if a["by_x"].is_number() || a["by_y"].is_number() => mac::look_around(a["by_x"].as_f64().unwrap_or(0.0), a["by_y"].as_f64().unwrap_or(0.0)),
        "move_mouse" => mac::move_mouse(num(a, "x")?, num(a, "y")?),
        "drag" => {
            let line = match a["line"].as_array() {
                Some(l) => l.iter().filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?))).collect(),
                None => vec![(num(a, "x")?, num(a, "y")?), (num(a, "to_x")?, num(a, "to_y")?)],
            };
            mac::drag(&line, s("button").unwrap_or("left"), s("keys").unwrap_or(""))
        }
        "scroll" if s("to").is_some() => scroll_to(s("to").unwrap_or(""), a),
        "scroll" => mac::scroll(a["x"].as_f64().zip(a["y"].as_f64()), a["down"].as_i64().unwrap_or(0), a["right"].as_i64().unwrap_or(0)),
        "shell" => mac::shell(s("command").ok_or("Which command?")?, a["timeout"].as_u64().unwrap_or(60)),
        "applescript" => mac::applescript(s("script").ok_or("Which script?")?),
        "media" => mac::media(s("action").ok_or("Which action?")?),
        "run_shortcut" => mac::shortcut(s("name").ok_or("Which shortcut?")?),
        other => extra::act(other, a).unwrap_or_else(|| Err(format!("Unknown tool {other}"))),
    }
}

fn reply(m: &Value, mind: bool) -> Option<Value> {
    let id = m.get("id")?.clone();
    let result = match m["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": m["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "dive", "version": env!("CARGO_PKG_VERSION") }
        }),
        "tools/list" => json!({ "tools": tools(mind) }),
        "tools/call" => {
            let p = &m["params"];
            let name = p["name"].as_str().filter(|n| !mind || MIND.contains(n)).unwrap_or("");
            if name == "screenshot" {
                *lock(&LAST) = None;
            }
            let said = |t: String| json!({ "type": "text", "text": t });
            let r = match name {
                "" => Err("Unknown or unavailable tool".into()),
                "open" if !["app", "url", "search", "settings", "path"].iter().any(|key| p["arguments"][*key].as_str().is_some_and(|s| !s.trim().is_empty())) => Err("What should I open?".into()),
                _ if pictured(name, &p["arguments"]) => look(name, &p["arguments"]),
                "do" if repeated(name, &p["arguments"]) => Ok(json!([said(TWICE.into())])),
                "do" => match hand::ask(json!({ "do": p["arguments"], "id": p["_meta"]["claudecode/toolUseId"] })) {
                    Some(r) if r["ok"] == true => {
                        let mut all: Vec<Value> = ["said", "list"].iter().filter_map(|k| r[*k].as_str().filter(|t| !t.is_empty())).map(|t| said(t.into())).collect();
                        if r["enough"] != true {
                            all.extend(see(&json!({})).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default());
                        }
                        Ok(Value::Array(all))
                    }
                    Some(r) if r["stop"] == true => Err(format!("Stopped: the user stopped Dive\n{}", r["said"].as_str().unwrap_or(""))),
                    Some(r) => Err(r["error"].as_str().unwrap_or("Could not do that").into()),
                    None => Err("Dive itself is not running, so nothing was done".into()),
                },
                _ => call(name, &p["arguments"]).map(|t| json!([said(t)])),
            };
            match r {
                Ok(content) => json!({ "content": content, "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            }
        }
        "ping" => json!({}),
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

// Requests the AI took back, as when the user says stop, and the one being worked on.
static TAKEN_BACK: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static CURRENT: Mutex<Value> = Mutex::new(Value::Null);
// When the user last said stop, and when the request being worked on came in.
static STOPPED: Mutex<Option<Instant>> = Mutex::new(None);
static CAME: Mutex<Option<Instant>> = Mutex::new(None);
static FOR_MIND: AtomicBool = AtomicBool::new(false);
// Whether this is the AI's own tools process, and not the app doing something itself.
pub static FOR_AI: AtomicBool = AtomicBool::new(false);

pub fn for_mind() -> bool {
    FOR_MIND.load(SeqCst)
}

// Whether what is being done now has to end, here or in the app.
pub fn taken_back() -> bool {
    crate::engine::STOP.get().is_some_and(|f| f())
}

// True once the request being worked on was taken back, or the AI that sent it is gone.
fn called_back() -> bool {
    let current = lock(&CURRENT).clone();
    if lock(&STOPPED).is_some_and(|s| lock(&CAME).is_none_or(|c| c <= s)) {
        return true;
    }
    crate::engine::orphaned() || lock(&TAKEN_BACK).contains(&current)
}

pub fn serve(mind: bool) {
    let _ = crate::engine::STOP.set(called_back);
    // Read apart from the work, so a request can be taken back while it runs.
    let (tx, rx) = std::sync::mpsc::channel::<(Value, Instant)>();
    FOR_MIND.store(mind, SeqCst);
    FOR_AI.store(!mind, SeqCst);
    if !mind {
        #[cfg(windows)]
        std::thread::spawn(mac::shell_ready);
        std::thread::spawn(|| hand::on_stop(|| *lock(&STOPPED) = Some(Instant::now())));
    }
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
            if m["method"] == "notifications/cancelled" {
                lock(&TAKEN_BACK).push(m["params"]["requestId"].clone());
            } else if tx.send((m, Instant::now())).is_err() {
                return;
            }
        }
    });
    let mut out = std::io::stdout();
    for (m, came) in rx {
        *lock(&CURRENT) = m["id"].clone();
        *lock(&CAME) = Some(came);
        if m.get("id").is_some() && taken_back() {
            continue;
        }
        if let Some(r) = reply(&m, mind)
            && writeln!(out, "{r}").and_then(|_| out.flush()).is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_script_that_does_nothing() {
        for t in ["return \"\"", "return", "delay 0", "", " return \"ok\" ", "\"\"", "return true"] {
            assert!(idle(t), "{t}");
        }
        for t in ["delay 1", "return name of front window", "tell application \"Finder\" to activate", "return \"a\" & (current date)", "beep", "display dialog \"hi\""] {
            assert!(!idle(t), "{t}");
        }
    }

    #[test]
    fn knows_the_end_of_a_page() {
        let page = |from: usize, clock: &str| json!((from..from + 60).map(|i| format!("word{i}")).chain([clock.to_string()]).collect::<Vec<_>>());
        assert!(same_view(&page(0, "15:01"), &page(0, "15:02")) && !same_view(&page(0, "15:01"), &page(20, "15:01")));
    }

    #[test]
    fn lists_tools_and_answers_ping() {
        let r = reply(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }), false).unwrap();
        assert!(r["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "open"));
        assert!(reply(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), false).is_none());
        let bad = reply(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "open", "arguments": {} } }), false).unwrap();
        assert_eq!(bad["result"]["isError"], true);
        assert!(!repeated("press_keys", &json!({ "keys": "cmd+shift+t" })) && repeated("press_keys", &json!({ "keys": "cmd+shift+t" })));
        assert!(!repeated("scroll", &json!({ "down": 1 })) && !repeated("scroll", &json!({ "down": 1 })));
        let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        for want in ["screenshot", "click", "drag", "scroll", "move_mouse", "shell", "applescript", "type_text", "press_keys"] {
            assert_eq!(names.contains(&want), want != "applescript" || cfg!(target_os = "macos"), "{want}");
        }
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend_from_slice(&1280u32.to_be_bytes());
        png.extend_from_slice(&831u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((1280, 831)));
        assert_eq!(png_size(b"nope"), None);
        for want in ["show", "clear_marks", "style", "setting", "recolor", "draw", "window", "filter", "repeat", "remove", "replace_text", "import_files"] {
            assert!(names.contains(&want), "{want}");
        }
    }

    #[test]
    fn writes_down_what_has_no_short_form() {
        let all = more();
        let names: Vec<String> = all.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["tool"].as_str().unwrap().to_string()).collect();
        assert!(["screenshot", "look_up", "recall", "draw", "later", "browser"].iter().all(|n| names.contains(&n.to_string())) && !SHORT.iter().any(|n| names.contains(&n.to_string())));
        assert!(tools(false).to_string().contains(BEFORE_CLICKS) && !all.contains(BEFORE_CLICKS));
    }

    #[test]
    fn the_answering_part_has_no_hands() {
        let r = reply(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }), true).unwrap();
        let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names, ["look_up", "screenshot", "watch", "show", "draw", "clear_marks", "recall"]);
        let r = reply(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "press_keys", "arguments": { "keys": "cmd+return" } } }), true).unwrap();
        assert_eq!(r["result"]["isError"], true);
    }

    #[test]
    fn drawings_and_colors_are_checked() {
        assert!(mark(&json!({ "kind": "scribble", "x": 1, "y": 1 })).unwrap_err().contains("Unknown kind"));
        assert!(mark(&json!({ "kind": "circle" })).is_err());
        assert_eq!(colors(&json!({ "background": " #1f8a4c ", "text": "Default" })), ("#1f8a4c".to_string(), String::new()));
        assert_eq!(colors(&json!({})), (String::new(), String::new()));
        assert_eq!(colors(&json!({ "background": "Cycle", "text": "white" })), ("cycle".to_string(), "white".to_string()));
    }
}
