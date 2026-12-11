# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# datetime: dates and times, timedelta arithmetic, weekdays, strftime
# and strptime, ISO text, and days between two dates.

from datetime import date, datetime, time, timedelta

d = date(2026, 12, 11)
print(d.isoformat(), d.weekday(), d.strftime("%d %b %Y"), d.strftime("%A"))
print((d + timedelta(days=30)).isoformat(), (d - timedelta(days=345)).isoformat())
print((date(2027, 1, 1) - d).days, date(2028, 2, 29).timetuple().tm_yday)
t = datetime.combine(d, time(14, 5, 9))
print(t.isoformat(), (t + timedelta(hours=10, minutes=1)).strftime("%Y-%m-%d %H:%M"))
parsed = datetime.strptime("2026-03-15 08:30", "%Y-%m-%d %H:%M")
print(parsed.date().isoformat(), parsed.hour, parsed.minute)
deadlines = [date(2027, 1, 5), date(2026, 12, 24), date(2027, 2, 1)]
print([x.isoformat() for x in sorted(deadlines)], min(deadlines) < d)
