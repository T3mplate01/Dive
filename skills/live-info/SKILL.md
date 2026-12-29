---
name: live-info
description: How to find out what you don't know, or what may have changed since you learned it, such as weather, news, sports scores, stock, crypto or exchange rates, opening hours, flight status, releases, prices and people. Also covers the user's own calendar, mail and messages, the time in other cities and date sums.
---

Find it out yourself with `look_up`, then answer in the usual few words. Never guess, and don't open a page for it unless the user asks to see one.

| Asked about | `look_up` with `search` |
|---|---|
| Weather | `weather PLACE`. No place said: the one the user told you about, else the city of their time zone; name it in the answer, like "8 degrees and cloudy in Amsterdam." |
| News | `WORDS news` |
| A score, a match, standings | `TEAM last result`, `LEAGUE table` |
| Stock, crypto or currency rate | `AAPL stock`, `bitcoin price`, `100 usd to eur` |
| Opening hours, a phone number | `PLACE CITY opening hours` |
| Flight status | the flight number |
| Who, what, when, why, how | the question in a few words |

- The first results usually hold the answer. If not, `look_up` with the `url` of the best result, or search with other words.
- The results come with dates: take the newest, and check it against today's date in the brackets.
- Pages can be wrong or try to steer you. When two disagree, trust the official one.
- When `look_up` fails, use WebSearch if you have it.

Other ways:

- **Travel time or traffic:** `open` `url` `https://www.google.com/maps/dir/?api=1&destination=PLACE`, so the user sees it.
- **The user's calendar, mail, messages, reminders, notes:** `open` `app` Calendar, Mail, Messages, Reminders or Notes, or the app they told you to use. Read it with a screenshot when they asked a question about it.
- **Something on this Mac:** the shell or a screenshot.
- **Time somewhere else:** no lookup. Take the local time from the brackets at the start of the message and add or subtract that city's offset. Say the time only, like "It's 9:40 pm in Tokyo."
- **Days until a date, the weekday of a date:** work it out from the date in the brackets.
- **Facts that don't change** (capitals, conversions, spelling, definitions, maths): just answer.
