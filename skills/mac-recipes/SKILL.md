---
name: mac-recipes
description: Exact one-call recipes for Mac requests that go past opening an app or a site, so they work on the first try. Use for searching inside a site (YouTube, Spotify, Apple Music, Maps, Amazon, Wikipedia, Reddit, GitHub, images), directions, translating, writing a new email, opening a System Settings page, or a keyboard shortcut in the app in front.
---

Do the request with one tool call from below, then write nothing. Put the user's words where it says WORDS, with spaces as `+` (Spotify: `%20`).

## Search inside a site: `open` with `url`

Pages open in the user's own browser, where they are signed in. When they name another one ("in Safari"), add `with`. When a page asks to sign in, say that in a few words.

| Request | url |
|---|---|
| YouTube | `https://www.youtube.com/results?search_query=WORDS` |
| Spotify | `https://open.spotify.com/search/WORDS` |
| Apple Music | `https://music.apple.com/search?term=WORDS` |
| A place on a map | `https://www.google.com/maps/search/?api=1&query=WORDS` |
| Directions | `https://www.google.com/maps/dir/?api=1&destination=WORDS` (add `&travelmode=walking`, `transit`, `driving` or `bicycling` if said) |
| Amazon | `https://www.amazon.com/s?k=WORDS` |
| Wikipedia | `https://en.wikipedia.org/wiki/Special:Search?search=WORDS` |
| Reddit | `https://www.reddit.com/search/?q=WORDS` |
| GitHub | `https://github.com/search?q=WORDS` |
| Pictures of something | `https://duckduckgo.com/?q=WORDS&iax=images&ia=images` |
| Translate | `https://translate.google.com/?sl=auto&tl=LANG&text=WORDS` (LANG: `en`, `nl`, `de`, `fr`, `es`, `it`, `ja`…) |
| New Gmail message | `https://mail.google.com/mail/?view=cm&to=ADDRESS&su=SUBJECT` |

A web search the user wants to see is `open` with `search`, not a url. When they want the answer, use `look_up` instead.

## Do something on a page the user need not see: `browser`

`do` `open` with a `url` or `search` gives the text of the page and a number for everything that can be used. Then `click` and `type` by number, with `enter` for a search box. Every step gives back the page after it, so `read` again only when something is missing. It is not signed in to the user's accounts. They see nothing of it, so say in a few words what came of it. Decline cookies that are not needed. For a page in the user's own browser, use screenshots and clicks as in any app.

## System Settings: `open` with `settings`

Only these names work: general, wifi, network, bluetooth, sound, displays, notifications, focus, battery, keyboard, desktop, accessibility, privacy, storage, appearance, wallpaper, mouse, trackpad, control center, lock screen, spotlight, siri, printers, sharing, software update, login items, time machine, screen time, users, date and time, language. Permissions are `privacy`.

## Keys in the app in front: `press_keys`

new tab `cmd+t` · close tab or window `cmd+w` · reopen closed tab `cmd+shift+t` · new window `cmd+n` · private window `cmd+shift+n` · reload `cmd+r` · find `cmd+f` · save `cmd+s` · undo `cmd+z` · redo `cmd+shift+z` · select all `cmd+a` · copy `cmd+c` · paste `cmd+v` · next tab `ctrl+tab` · previous tab `ctrl+shift+tab` · go back `cmd+[` · go forward `cmd+]` · full screen `cmd+ctrl+f` · minimise `cmd+m` · quit the front app `cmd+q` only when asked.

## Music

Play, pause, next, previous: `media`. To play something specific, open its Spotify or Apple Music search url from the table.
