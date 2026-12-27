#!/usr/bin/env node
// Generate the README language switcher and local status badges.
//
// GitHub renders README images through Camo, and third-party badge hosts such as
// shields.io can be unreachable for some readers. These assets are plain local SVG
// files committed under assets/readme, so the README has no external image
// dependency. Run with `node scripts/gen-readme-assets.mjs`; add `--check` to
// verify that the checked-in SVGs and README blocks are up to date.
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const assetsDir = join(root, "assets", "readme");
const langDir = join(assetsDir, "languages");
const badgeDir = join(assetsDir, "badges");
const checkOnly = process.argv.includes("--check");

const cargo = await readFile(join(root, "Cargo.toml"), "utf8");
const version = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) throw new Error("Cargo.toml package version not found");
const slintLine = cargo.split(/\r?\n/).find((line) => line.startsWith("slint = "));
const slintVersion = slintLine?.match(/version\s*=\s*"~?([^"]+)"/)?.[1];
if (!slintVersion) throw new Error("slint dependency version not found in Cargo.toml");

const esc = (text) => String(text).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const n = (v) => Math.round(v * 100) / 100;

// ---------------------------------------------------------------------------
// Language switcher — adapted from the Argus README lang-bar pattern:
// centered ghost tabs, native language names, active accent pill, and a
// separate light/dark SVG selected with <picture> (prefers-color-scheme).
// The little three-bar glyph is an arpeggio/equalizer motif for Arpeggio.
// ---------------------------------------------------------------------------
const LANGS = [
  { id: "zh", name: "简体中文", readme: "README.md", labelW: 50 },
  { id: "en", name: "English", readme: "README.en.md", labelW: 39.19 },
];
const themes = ["light", "dark"];
const states = ["active", "inactive"];
const LANG_START = "<!-- languages:start · node scripts/gen-readme-assets.mjs -->";
const LANG_END = "<!-- languages:end -->";
const BADGE_START = "<!-- badges:start · node scripts/gen-readme-assets.mjs -->";
const BADGE_END = "<!-- badges:end -->";

const palettes = {
  light: {
    activeTop: "#f2f8ff", activeBot: "#e5f1fd", border: "#d1d9e0", accentBorder: "#5398d6",
    inkActive: "#004b8d", inkIdle: "#424a53", accent: "#0067c0", dotDim: "#d8dee4",
    dotIdle: "#8c959f", innerLight: "#ffffff", innerOpacity: ".75",
  },
  dark: {
    activeTop: "#1b3142", activeBot: "#13202c", border: "#3d444d", accentBorder: "#3e9dd2",
    inkActive: "#f0f6fc", inkIdle: "#b8c0ca", accent: "#4cc2ff", dotDim: "#373e47",
    dotIdle: "#7d8590", innerLight: "#4cc2ff", innerOpacity: ".16",
  },
};
const FONT = "'Segoe UI Variable Text','Segoe UI',system-ui,-apple-system,BlinkMacSystemFont,'PingFang SC','Microsoft YaHei UI','Microsoft YaHei','Noto Sans CJK SC','Noto Sans SC',sans-serif";
const H = 32;
const FONT_SIZE = 12.5;
const TEXT_X = 32;
const TEXT_Y = 19.1;
const PAD_R = 11;
const BAR_X = [10, 15, 20];
const BAR_H = [5, 8, 11];
const BAR_Y = [20, 17, 14];
const IND_W = 16;
const IND_H = 3;
const IND_Y = 27.5;

function langBadge(lang, active, theme) {
  const copy = LANGS.find((l) => l.id === lang);
  const c = palettes[theme];
  const W = Math.ceil(TEXT_X + copy.labelW + PAD_R);
  const head = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(copy.name)}"><title>${esc(copy.name)}</title><style>.t{font-family:${FONT}}</style>`;
  const label = `<text x="${TEXT_X}" y="${TEXT_Y}" class="t" font-size="${FONT_SIZE}"${active ? ' font-weight="600"' : ''} fill="${active ? c.inkActive : c.inkIdle}" textLength="${n(copy.labelW)}" lengthAdjust="spacing">${esc(copy.name)}</text>`;
  const bars = BAR_X.map((x, i) => `<rect x="${x}" y="${BAR_Y[i]}" width="3" height="${BAR_H[i]}" rx="1.5" fill="${active ? c.accent : i === 2 ? c.dotIdle : c.dotDim}"${active ? '' : i < 2 ? ' opacity=".65"' : ''}/>`).join("");
  if (active) {
    const indX = n((W - IND_W) / 2);
    return { width: W, svg: head +
      `<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${c.activeTop}"/><stop offset="1" stop-color="${c.activeBot}"/></linearGradient></defs>` +
      `<rect x=".5" y=".5" width="${W - 1}" height="${H - 1}" rx="7.5" fill="url(#g)" stroke="${c.accentBorder}"/>` +
      `<rect x="1.5" y="1.5" width="${W - 3}" height="${H - 3}" rx="6.5" fill="none" stroke="${c.innerLight}" stroke-opacity="${c.innerOpacity}"/>` +
      bars + label + `<rect x="${indX}" y="${IND_Y}" width="${IND_W}" height="${IND_H}" rx="1.5" fill="${c.accent}"/></svg>` };
  }
  return { width: W, svg: head + bars + label +
    `<line x1="6" y1="${H - 1.5}" x2="${W - 6}" y2="${H - 1.5}" stroke="${c.border}" stroke-opacity=".4"/></svg>` };
}

function languageBlock(currentLang) {
  const items = LANGS.map((lang) => {
    const active = lang.id === currentLang;
    const href = active ? "#arpeggio" : `./${lang.readme}`;
    const prefix = `./assets/readme/languages/${lang.id}-${active ? "active" : "inactive"}`;
    return `  <a href="${href}"><picture><source media="(prefers-color-scheme: dark)" srcset="${prefix}-dark.svg"><img src="${prefix}-light.svg" alt="${esc(lang.name)}" height="${H}"></picture></a>`;
  });
  return [LANG_START, '<p align="center">', ...items, "</p>", LANG_END].join("\n");
}

// ---------------------------------------------------------------------------
// Local flat badges — same labels/colours as the former shields.io badges,
// but committed as SVG so no third-party image host is required.
// ---------------------------------------------------------------------------
const BADGES = [
  { id: "version", label: "Version", value: `v${version}`, color: "#0d8fa3", href: "https://github.com/Crequency/Arpeggio/releases/latest" },
  { id: "rust", label: "Rust", value: "stable", color: "#b86b3d" },
  { id: "slint", label: "Slint", value: slintVersion, color: "#4f5bd5" },
  { id: "windows", label: "Windows", value: "10/11 x64", color: "#1f5fd0" },
  { id: "license", label: "License", value: "Apache-2.0", color: "#6d4fd0" },
];
const BADGE_LABEL = "#0b1325";
const BADGE_H = 22;

function badgeSvg(badge) {
  const leftW = Math.ceil(badge.label.length * 6.3) + 16;
  const rightW = Math.ceil(badge.value.length * 6.3) + 16;
  const W = leftW + rightW;
  const title = `${badge.label} ${badge.value}`;
  const labelW = badge.label.length * 6.3;
  const valueW = badge.value.length * 6.3;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${BADGE_H}" viewBox="0 0 ${W} ${BADGE_H}" role="img" aria-label="${esc(title)}"><title>${esc(title)}</title><clipPath id="r"><rect width="${W}" height="${BADGE_H}" rx="4"/></clipPath><g clip-path="url(#r)"><rect width="${leftW}" height="${BADGE_H}" fill="${BADGE_LABEL}"/><rect x="${leftW}" width="${rightW}" height="${BADGE_H}" fill="${badge.color}"/><rect width="${W}" height="11" fill="#ffffff" opacity=".06"/></g><g font-family="'Segoe UI',Helvetica,Arial,sans-serif" font-size="11" font-weight="600" fill="#ffffff" text-anchor="middle"><text x="${n(leftW / 2)}" y="15.2" textLength="${n(labelW)}" lengthAdjust="spacing">${esc(badge.label)}</text><text x="${n(leftW + rightW / 2)}" y="15.2" textLength="${n(valueW)}" lengthAdjust="spacing">${esc(badge.value)}</text></g></svg>`;
}

function badgeBlock() {
  const lines = [BADGE_START, '<p align="center">'];
  for (const badge of BADGES) {
    const title = `${badge.label} ${badge.value}`;
    const img = `<img src="./assets/readme/badges/${badge.id}.svg" alt="${esc(title)}" height="${BADGE_H}">`;
    lines.push(`  ${badge.href ? `<a href="${badge.href}">${img}</a>` : img}`);
  }
  lines.push("</p>", BADGE_END);
  return lines.join("\n");
}

const READMES = [
  { file: "README.md", lang: "zh", legacy: "中文 | [English](./README.en.md)" },
  { file: "README.en.md", lang: "en", legacy: "[中文](./README.md) | English" },
];

function upsertBlock(raw, start, end, block, fallbackRegex, label) {
  const a = raw.indexOf(start);
  const b = raw.indexOf(end);
  if (a >= 0 && b > a) return raw.slice(0, a) + block + raw.slice(b + end.length);
  const replaced = raw.replace(fallbackRegex, block);
  if (replaced === raw) throw new Error(`could not find ${label} block in README`);
  return replaced;
}

// The language switcher belongs just above the badges (not above the banner).
// Remove any previous block, normalize surrounding blank lines and reinsert it.
function placeLanguageBeforeBadges(raw, block) {
  const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const without = raw.replace(new RegExp(`${escape(LANG_START)}[\\s\\S]*?${escape(LANG_END)}\\r?\\n*`), "");
  const badgeAt = without.indexOf(BADGE_START);
  if (badgeAt < 0) throw new Error("badges block not found; cannot place language switcher");
  const before = without.slice(0, badgeAt).replace(/\r?\n+$/, "");
  return `${before}\n\n${block}\n\n${without.slice(badgeAt)}`;
}

const nextReadmes = new Map();
for (const r of READMES) {
  let text = await readFile(join(root, r.file), "utf8");
  const legacyLanguage = new RegExp(`^${r.legacy.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\s*$`, "m");
  text = upsertBlock(text, LANG_START, LANG_END, languageBlock(r.lang), legacyLanguage, "language");
  const legacyBadges = /<p align="center">\r?\n  <a href="https:\/\/github\.com\/Crequency\/Arpeggio\/releases\/latest"><img src="https:\/\/img\.shields\.io\/badge\/Version-[\s\S]*?<\/p>/;
  text = upsertBlock(text, BADGE_START, BADGE_END, badgeBlock(), legacyBadges, "badges");
  text = placeLanguageBeforeBadges(text, languageBlock(r.lang));
  nextReadmes.set(r.file, text);
}

const outputs = new Map();
for (const lang of LANGS) for (const active of states) for (const theme of themes) {
  const state = active === "active";
  outputs.set(join(langDir, `${lang.id}-${active}-${theme}.svg`), langBadge(lang.id, state, theme).svg);
}
for (const badge of BADGES) outputs.set(join(badgeDir, `${badge.id}.svg`), badgeSvg(badge));

let stale = 0;
for (const [path, expected] of outputs) {
  let actual = null;
  try { actual = await readFile(path, "utf8"); } catch {}
  if (actual !== expected) {
    stale++;
    if (checkOnly) console.error(`stale asset: ${path.slice(root.length + 1)}`);
    else { await mkdir(dirname(path), { recursive: true }); await writeFile(path, expected, "utf8"); }
  }
}
for (const [file, expected] of nextReadmes) {
  const path = join(root, file);
  const actual = await readFile(path, "utf8");
  if (actual !== expected) {
    stale++;
    if (checkOnly) console.error(`stale README block: ${file}`);
    else await writeFile(path, expected, "utf8");
  }
}
if (checkOnly && stale) { console.error(`README assets are out of date (${stale} stale). Run node scripts/gen-readme-assets.mjs`); process.exit(1); }
if (checkOnly) console.log("README assets are up to date.");
else console.log(`Generated ${outputs.size} SVGs and updated ${READMES.length} READMEs.`);
