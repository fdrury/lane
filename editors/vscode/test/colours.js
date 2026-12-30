// The colour check of LN-1518 and LN-1664: tokenizes Lane files with VS
// Code's own TextMate engine and the grammar, colours them with VS Code's
// default themes (Dark 2026, Light 2026, Dark+, Light+), and reports which
// of the grammar's scopes land on which colour, and every character of
// code shown in a red. It needs a VS Code install, whose Electron runs it
// as Node (nothing is installed):
//
//   ELECTRON_RUN_AS_NODE=1 "%LOCALAPPDATA%/Programs/Microsoft VS Code/Code.exe" \
//       editors/vscode/test/colours.js [--table] [--app <resources/app>] [file or folder ...]
//
// With no files it checks every `.lane`, `.recipe` and `.liner` file in the
// repository but the deliberately wrong ones. `--table` prints each scope's
// colour in each theme. Exits 1 if any code (not a string, not a mark of
// `invalid`, LN-1565) is red, or a context's name is in the plain text
// colour (LN-1680), 0 otherwise, and 0 with a note when no VS
// Code is found. The themes are read from the same install as the engine,
// or from `--app` (another version's resources/app folder).
'use strict';

const fs = require('fs');
const path = require('path');

const args = process.argv.slice(2);
let table = false;
let app = process.env.VSCODE_APP || (process.resourcesPath ? path.join(process.resourcesPath, 'app') : '');
const inputs = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--table') table = true;
  else if (args[i] === '--app') app = args[++i];
  else inputs.push(args[i]);
}

function findModule(name) {
  for (const base of ['node_modules.asar', 'node_modules']) {
    const p = path.join(app, base, name);
    if (fs.existsSync(p)) return p;
  }
  return null;
}

const tmPath = app && findModule('vscode-textmate');
const onigPath = app && findModule('vscode-oniguruma');
if (!tmPath || !onigPath) {
  console.log('colours: skipped, no VS Code found (run with ELECTRON_RUN_AS_NODE=1 and VS Code\'s Code.exe, or give --app)');
  process.exit(0);
}
const tm = require(tmPath);
const onig = require(onigPath);

const repo = path.resolve(__dirname, '..', '..', '..');
const grammarPath = path.join(__dirname, '..', 'syntaxes', 'lane.tmLanguage.json');
const themeDir = path.join(app, 'extensions', 'theme-defaults', 'themes');
const THEMES = [
  ['Dark 2026', '2026-dark.json'],
  ['Light 2026', '2026-light.json'],
  ['Dark+', 'dark_plus.json'],
  ['Light+', 'light_plus.json'],
];
// Files that are wrong on purpose: their red is meant.
const DELIBERATELY_WRONG = [/language[\\/]examples[\\/]mistakes\.lane$/, /language[\\/]stage1[\\/]tests[\\/]/];

/** JSON with comments and trailing commas, as VS Code's theme files are. */
function parseJsonc(text) {
  let out = '';
  let inString = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (inString) {
      out += c;
      if (c === '\\') out += text[++i];
      else if (c === '"') inString = false;
    } else if (c === '"') {
      inString = true;
      out += c;
    } else if (c === '/' && text[i + 1] === '/') {
      while (i < text.length && text[i] !== '\n') i++;
      out += '\n';
    } else if (c === '/' && text[i + 1] === '*') {
      i = text.indexOf('*/', i + 2) + 1;
    } else {
      out += c;
    }
  }
  return JSON.parse(out.replace(/,(\s*[}\]])/g, '$1'));
}

/** A theme's token colours and editor colours, its `include`s first. */
function loadTheme(file) {
  const t = parseJsonc(fs.readFileSync(file, 'utf8'));
  let tokenColors = [];
  let colors = {};
  if (t.include) {
    const base = loadTheme(path.join(path.dirname(file), t.include));
    tokenColors = base.tokenColors;
    colors = base.colors;
  }
  return {
    tokenColors: tokenColors.concat(Array.isArray(t.tokenColors) ? t.tokenColors : []),
    colors: Object.assign({}, colors, t.colors || {}),
  };
}

function listFiles() {
  const found = [];
  const walk = (p) => {
    const st = fs.statSync(p);
    if (st.isDirectory()) {
      for (const name of fs.readdirSync(p)) {
        if (name === 'node_modules' || name === 'target' || name.startsWith('.')) continue;
        walk(path.join(p, name));
      }
    } else if (/\.(lane|recipe|liner)$/.test(p)) {
      found.push(p);
    }
  };
  if (inputs.length) {
    for (const p of inputs) walk(path.resolve(p));
    return found;
  }
  walk(repo);
  return found.filter((f) => !DELIBERATELY_WRONG.some((re) => re.test(f)));
}

/** Red: a hue within 15 degrees of pure red, saturated, neither near black nor near white. */
function isRed(hex) {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(hex || '');
  if (!m) return false;
  const [r, g, b] = [m[1], m[2], m[3]].map((h) => parseInt(h, 16) / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  if (d === 0) return false;
  const s = d / (1 - Math.abs(2 * l - 1));
  let h;
  if (max === r) h = 60 * (((g - b) / d) % 6);
  else if (max === g) h = 60 * ((b - r) / d + 2);
  else h = 60 * ((r - g) / d + 4);
  if (h < 0) h += 360;
  return (h <= 15 || h >= 345) && s >= 0.35 && l >= 0.2 && l <= 0.85;
}

// A string's own text, escapes and quotes take the theme's string colours,
// which Light+ makes red for every language: not code.
const STRING_LEAF = /^(string\.|punctuation\.definition\.string\.|constant\.character\.escape\.)/;
// Reds that are known and waiting for a decision: reported, not counted.
// None now; Light+'s context names (LN-1680) were the last.
const KNOWN = [];
// Scopes that must have a colour of their own, not the theme's plain text
// colour, in every theme: a context's name (LN-1012, LN-1680).
const COLOURED = [/^support\.class\.component\.context\./];

async function main() {
  const wasm = fs.readFileSync(path.join(onigPath, 'release', 'onig.wasm'));
  await onig.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
  const onigLib = Promise.resolve({
    createOnigScanner: (sources) => new onig.OnigScanner(sources),
    createOnigString: (s) => new onig.OnigString(s),
  });
  const files = listFiles();
  const texts = files.map((f) => fs.readFileSync(f, 'utf8').replace(/\r\n/g, '\n').split('\n'));
  let red = 0;
  let uncoloured = 0;
  const scopeColours = new Map(); // leaf scope -> theme -> colour -> chars
  for (const [themeName, themeFile] of THEMES) {
    const themePath = path.join(themeDir, themeFile);
    if (!fs.existsSync(themePath)) {
      console.log(`${themeName}: no ${themeFile} in this VS Code, skipped`);
      continue;
    }
    const theme = loadTheme(themePath);
    const settings = [
      { settings: { foreground: theme.colors['editor.foreground'] || '#000000', background: theme.colors['editor.background'] || '#ffffff' } },
    ].concat(theme.tokenColors);
    const registry = new tm.Registry({
      onigLib,
      loadGrammar: async () => tm.parseRawGrammar(fs.readFileSync(grammarPath, 'utf8'), grammarPath),
      theme: { name: themeName, settings },
    });
    const grammar = await registry.loadGrammar('source.lane');
    const colorMap = registry.getColorMap();
    const plain = (theme.colors['editor.foreground'] || '#000000').toLowerCase();
    const redHere = new Map(); // leaf scope -> { chars, sample }
    const plainHere = new Map(); // leaf scope -> { chars, sample }, of COLOURED scopes
    files.forEach((file, fi) => {
      let state = tm.INITIAL;
      texts[fi].forEach((line, li) => {
        const scoped = grammar.tokenizeLine(line, state);
        const coloured = grammar.tokenizeLine2(line, state);
        state = scoped.ruleStack;
        const colourAt = new Array(line.length);
        const words = coloured.tokens;
        for (let k = 0; k < words.length; k += 2) {
          const start = words[k];
          const end = k + 2 < words.length ? words[k + 2] : line.length;
          // Foreground: bits 15 to 23 of the token's metadata.
          const fg = colorMap[(words[k + 1] >>> 15) & 0x1ff];
          for (let c = start; c < end; c++) colourAt[c] = fg;
        }
        for (const t of scoped.tokens) {
          const leaf = t.scopes[t.scopes.length - 1];
          if (leaf === 'source.lane' && line.slice(t.startIndex, t.endIndex).trim() === '') continue;
          const colour = (colourAt[t.startIndex] || '').toLowerCase();
          const n = t.endIndex - t.startIndex;
          if (!scopeColours.has(leaf)) scopeColours.set(leaf, new Map());
          const byTheme = scopeColours.get(leaf);
          if (!byTheme.has(themeName)) byTheme.set(themeName, new Map());
          byTheme.get(themeName).set(colour, (byTheme.get(themeName).get(colour) || 0) + n);
          if (COLOURED.some((re) => re.test(leaf)) && (colour === plain || colour === '')) {
            if (!plainHere.has(leaf)) {
              plainHere.set(leaf, { chars: 0, sample: `${path.relative(repo, file)}:${li + 1}: ${line.slice(t.startIndex, t.endIndex)}` });
            }
            plainHere.get(leaf).chars += n;
            uncoloured += n;
          }
          if (!isRed(colour)) continue;
          if (t.scopes.some((s) => s.startsWith('invalid.'))) continue;
          if (STRING_LEAF.test(leaf)) continue;
          const known = KNOWN.find((k) => k.theme === themeName && k.scope.test(leaf));
          if (!redHere.has(leaf)) {
            redHere.set(leaf, {
              chars: 0,
              colour,
              known: known ? known.finding : '',
              sample: `${path.relative(repo, file)}:${li + 1}: ${line.slice(t.startIndex, t.endIndex)}`,
            });
          }
          redHere.get(leaf).chars += n;
          if (!known) red += n;
        }
      });
    });
    let total = 0;
    for (const v of redHere.values()) if (!v.known) total += v.chars;
    console.log(`${themeName}: ${files.length} files, ${total} red character(s) of code`);
    for (const [leaf, v] of redHere) {
      console.log(`  ${leaf} ${v.colour}: ${v.chars}${v.known ? `, known (${v.known})` : ''} (${v.sample})`);
    }
    for (const [leaf, v] of plainHere) {
      console.log(`  ${leaf} in the plain text colour ${plain}: ${v.chars} (${v.sample})`);
    }
  }
  if (table) {
    const names = THEMES.map(([n]) => n);
    console.log(`\nscope | ${names.join(' | ')}`);
    for (const leaf of [...scopeColours.keys()].sort()) {
      const cells = names.map((n) => {
        const m = scopeColours.get(leaf).get(n);
        if (!m) return '-';
        return [...m.entries()].sort((a, b) => b[1] - a[1]).map(([c]) => c + (isRed(c) ? ' (red)' : '')).join(', ');
      });
      console.log(`${leaf} | ${cells.join(' | ')}`);
    }
  }
  process.exitCode = red || uncoloured ? 1 : 0;
}

main().catch((e) => {
  console.error(e);
  process.exitCode = 2;
});
