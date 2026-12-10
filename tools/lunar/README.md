# Lunar month table (ADR-0004)

`gen-lunar-months.js` writes `migrations/20261202000002_seed_lunar_months.sql` (and, with
`--web`, the same table for the web app). The planner service only looks dates up in that table.

```bash
cd tools/lunar
npm ci --ignore-scripts
npm run generate                       # seed migration
node gen-lunar-months.js --web > ../../../web/lib/lunar/months-data.ts
npm run report                         # disputes as JSON
```

## How the table is checked

- **Source:** `lunar-date-vn` (Hồ Ngọc Đức's tables). Before 1968 Vietnam used the UTC+8
  calendar; the library follows that.
- **From 1968:** every day must agree with `vietnamese-date` (computes in UTC+7).
- **Every month:** must start on the day of the astronomical new moon (`astronomy-engine`) in
  the zone of its era: UTC+8 before 1968, UTC+7 from 1968.
- Known Tết dates (incl. 1985 and 2007, where Vietnam and China differ) and recent leap months.

A month failing a check is a *dispute*. Disputes must match `reviewed-disputes.json` exactly, or
the script stops: a new library version that changes anything has to be reviewed again.

## Reviewed disputes (15)

- 8 months where the new moon falls within 0–7 minutes of midnight (1906, 1914, 1916, 1920,
  2054, 2077, 2085, 2175): below what these checks can settle, so the source value is kept.
- 6 months after 1968 where `vietnamese-date` gives another day (2062: an invalid day 0) while
  `lunar-date-vn` matches the new moon: kept.
- **1925/1 (Tết Ất Sửu)** — `lunar-date-vn` says 25/01/1925, but the new moon was at 22:45 UTC+8
  on 24/01 (75 minutes from midnight) and 24/01 is also the Chinese New Year. Verdict
  `astronomy`: the month starts on 24/01/1925 and 1924/12 gets 29 days.

Pinned versions: `lunar-date-vn@1.0.6`, `vietnamese-date@1.1.1`, `astronomy-engine@2.1.19`. All
three are plain computation code (no network, file or process access); read the diff before
upgrading.
