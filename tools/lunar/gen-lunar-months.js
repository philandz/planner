#!/usr/bin/env node
/**
 * Generates planner_lunar_months (ADR-0004): one row per Vietnamese lunar month.
 *
 * Source: lunar-date-vn (Hồ Ngọc Đức's tables). Checks, all automatic:
 *   1. From 1968 (Vietnam's lunar calendar uses UTC+7) every day must agree with vietnamese-date.
 *      vietnamese-date always computes in UTC+7, so it cannot check the years before 1968, when
 *      Vietnam followed the UTC+8 calendar.
 *   2. Every month must start on the day of the astronomical new moon (astronomy-engine) in the
 *      zone of its era: UTC+8 before 1968, UTC+7 from 1968.
 *   3. Known Tết dates and leap months.
 * Months failing 1 or 2 are disputes. They must match reviewed-disputes.json exactly (reviewed by a
 * person, see README); any new or vanished dispute stops the run. Each reviewed dispute has a
 * verdict: "keep" (lunar-date-vn's value) or "astronomy" (the month starts on the new-moon day; the
 * month before it gets one day more or less).
 *
 * Usage: node gen-lunar-months.js > ../../migrations/20261202000002_seed_lunar_months.sql
 *        node gen-lunar-months.js --report   (prints the disputes as JSON)
 *        node gen-lunar-months.js --web > <web>/lib/lunar/months-data.ts  (same table for the web)
 */
"use strict";
const fs = require("fs");
const path = require("path");
const { SolarDate } = require("lunar-date-vn");
const VietnameseDate = require("vietnamese-date").default;
const Astronomy = require("astronomy-engine");

const FIRST = Date.UTC(1900, 0, 31); // Tết 1900
const LAST = Date.UTC(2199, 11, 31); // end of lunar-date-vn's range
const UTC7_FROM = Date.UTC(1968, 0, 1);
const DAY = 86_400_000;

const KNOWN_TET = {
  1968: "1968-01-29", 1985: "1985-01-21", 1990: "1990-01-27", 2000: "2000-02-05", 2007: "2007-02-17",
  2020: "2020-01-25", 2021: "2021-02-12", 2022: "2022-02-01", 2023: "2023-01-22", 2024: "2024-02-10",
  2025: "2025-01-29", 2026: "2026-02-17",
};
const KNOWN_LEAP = { 2017: 6, 2020: 4, 2023: 2, 2025: 6 };

const iso = (ms) => new Date(ms).toISOString().slice(0, 10);
const fmt = (x) => `${x.y}/${x.m}${x.leap ? "N" : ""}/${x.d}`;

function viaLunarDateVn(ms) {
  const d = new Date(ms);
  const g = new SolarDate({ day: d.getUTCDate(), month: d.getUTCMonth() + 1, year: d.getUTCFullYear() })
    .toLunarDate()
    .get();
  return { y: g.year, m: g.month, d: g.day, leap: Boolean(g.leap_month) };
}

function viaVietnameseDate(ms) {
  const v = new VietnameseDate(iso(ms));
  return { y: v.year, m: v.month, d: v.day, leap: Boolean(v.isLeapMonth) };
}

// Astronomical new moons → local date of each, per zone, and minutes from local midnight.
const newMoon = new Map(); // `${zone}:${date}` -> minutes from midnight
for (let t = new Date(FIRST - 40 * DAY); t.getTime() < LAST + 40 * DAY; ) {
  const at = Astronomy.SearchMoonPhase(0, t, 40).date;
  for (const zone of [7, 8]) {
    const local = new Date(at.getTime() + zone * 3_600_000);
    const mins = local.getUTCHours() * 60 + local.getUTCMinutes();
    newMoon.set(`${zone}:${iso(local.getTime())}`, Math.min(mins, 1440 - mins));
  }
  t = new Date(at.getTime() + 20 * DAY);
}

const months = [];
const libDisagree = new Map(); // month index -> first disagreeing day
for (let ms = FIRST; ms <= LAST; ms += DAY) {
  const a = viaLunarDateVn(ms);
  if (a.d === 1) months.push({ lunar_year: a.y, lunar_month: a.m, is_leap: a.leap, start: ms });
  if (ms >= UTC7_FROM) {
    const b = viaVietnameseDate(ms);
    if (a.y !== b.y || a.m !== b.m || a.d !== b.d || a.leap !== b.leap) {
      const i = months.length - 1;
      if (!libDisagree.has(i)) libDisagree.set(i, `${iso(ms)} lunar-date-vn ${fmt(a)} / vietnamese-date ${fmt(b)}`);
    }
  }
}

const rows = [];
const disputes = [];
for (let i = 0; i + 1 < months.length; i++) {
  const m = months[i];
  const days = Math.round((months[i + 1].start - m.start) / DAY);
  if (days !== 29 && days !== 30) throw new Error(`month of ${days} days at ${iso(m.start)}`);
  const row = { lunar_year: m.lunar_year, lunar_month: m.lunar_month, is_leap: m.is_leap, start_date: iso(m.start), days };
  rows.push(row);

  const zone = m.start < UTC7_FROM ? 8 : 7;
  const reasons = [];
  if (libDisagree.has(i)) reasons.push(`libraries: ${libDisagree.get(i)}`);
  let newMoonDate = null;
  if (!newMoon.has(`${zone}:${row.start_date}`)) {
    newMoonDate = [-1, 1].map((k) => iso(m.start + k * DAY)).find((d) => newMoon.has(`${zone}:${d}`)) ?? null;
    reasons.push(
      `new moon (UTC+${zone}) on ${newMoonDate ?? "?"}, ${newMoonDate ? newMoon.get(`${zone}:${newMoonDate}`) : "?"} min from midnight`,
    );
  }
  if (reasons.length) {
    disputes.push({
      start_date: row.start_date,
      lunar: `${row.lunar_year}/${row.lunar_month}${row.is_leap ? "N" : ""}`,
      new_moon_date: newMoonDate,
      reasons,
    });
  }
}

for (const [year, date] of Object.entries(KNOWN_TET)) {
  const r = rows.find((x) => x.lunar_year === Number(year) && x.lunar_month === 1 && !x.is_leap);
  if (!r || r.start_date !== date) throw new Error(`Tết ${year}: expected ${date}, got ${r && r.start_date}`);
}
for (const [year, month] of Object.entries(KNOWN_LEAP)) {
  const leaps = rows.filter((x) => x.lunar_year === Number(year) && x.is_leap).map((x) => x.lunar_month);
  if (leaps.length !== 1 || leaps[0] !== month) throw new Error(`leap ${year}: expected ${month}, got ${leaps}`);
}
for (let y = 1900; y <= 2198; y++) {
  const ys = rows.filter((x) => x.lunar_year === y);
  if (ys.length < 12 || ys.length > 13 || ys.filter((x) => x.is_leap).length !== ys.length - 12) {
    throw new Error(`lunar year ${y} has ${ys.length} months`);
  }
}

if (process.argv.includes("--report")) {
  process.stdout.write(JSON.stringify(disputes, null, 2) + "\n");
  process.exit(0);
}

const reviewed = JSON.parse(fs.readFileSync(path.join(__dirname, "reviewed-disputes.json"), "utf8"));
const key = (d) => `${d.start_date} ${d.lunar}`;
const want = new Set(reviewed.map(key));
const got = new Set(disputes.map(key));
const added = [...got].filter((k) => !want.has(k));
const gone = [...want].filter((k) => !got.has(k));
if (added.length || gone.length) {
  throw new Error(`disputes changed — review them first.\n new: ${added.join(", ") || "-"}\n gone: ${gone.join(", ") || "-"}`);
}

// Apply "astronomy" verdicts: move the month start to the new-moon day.
const overridden = [];
for (const r of reviewed) {
  if (r.verdict === "keep") continue;
  if (r.verdict !== "astronomy") throw new Error(`unknown verdict ${r.verdict} for ${key(r)}`);
  const d = disputes.find((x) => key(x) === key(r));
  if (!d.new_moon_date) throw new Error(`no new-moon date for ${key(r)}`);
  const i = rows.findIndex((x) => x.start_date === r.start_date);
  const shift = Math.round((Date.parse(d.new_moon_date) - Date.parse(r.start_date)) / DAY);
  rows[i].start_date = d.new_moon_date;
  rows[i].days -= shift;
  rows[i - 1].days += shift;
  for (const x of [rows[i - 1], rows[i]]) {
    if (x.days !== 29 && x.days !== 30) throw new Error(`override ${key(r)} gives a ${x.days}-day month`);
  }
  overridden.push(`${r.lunar} → ${d.new_moon_date}`);
}

if (process.argv.includes("--web")) {
  // One char per month from the first row: 48 + month*4 + leap*2 + (days-29). Years advance on
  // each regular month 1.
  const encoded = rows.map((r) => String.fromCharCode(48 + r.lunar_month * 4 + (r.is_leap ? 2 : 0) + (r.days - 29))).join("");
  process.stdout.write(
    [
      "// GENERATED by planner/tools/lunar/gen-lunar-months.js --web — do not edit.",
      "// Same table as the planner_lunar_months seed (ADR-0004), so web and API always agree.",
      `export const LUNAR_FIRST_START = ${JSON.stringify(rows[0].start_date)};`,
      `export const LUNAR_FIRST_YEAR = ${rows[0].lunar_year};`,
      "/** One char per month: code - 48 = month*4 + leap*2 + (days-29). */",
      `export const LUNAR_MONTHS = ${JSON.stringify(encoded)};`,
      "",
    ].join("\n"),
  );
  process.stderr.write(`ok: ${rows.length} months for the web\n`);
  process.exit(0);
}

const out = [
  "-- Vietnamese lunar months (ADR-0004). GENERATED by tools/lunar/gen-lunar-months.js — do not edit.",
  "-- Source lunar-date-vn@1.0.6; checked against vietnamese-date@1.1.1 (from 1968) and",
  `-- astronomy-engine@2.1.19 new moons. ${disputes.length} reviewed disputes: tools/lunar/reviewed-disputes.json.`,
  `-- Moved to the new-moon day: ${overridden.join(", ") || "none"}.`,
  `-- ${rows.length} months, ${rows[0].start_date} .. ${rows[rows.length - 1].start_date}.`,
  "",
];
for (let i = 0; i < rows.length; i += 500) {
  out.push("INSERT IGNORE INTO planner_lunar_months (lunar_year, lunar_month, is_leap, start_date, days) VALUES");
  out.push(
    rows
      .slice(i, i + 500)
      .map((r) => `(${r.lunar_year},${r.lunar_month},${r.is_leap ? 1 : 0},'${r.start_date}',${r.days})`)
      .join(",\n") + ";",
    "",
  );
}
process.stdout.write(out.join("\n"));
process.stderr.write(`ok: ${rows.length} months, ${rows[0].start_date} .. ${rows[rows.length - 1].start_date}, ${disputes.length} reviewed disputes\n`);
