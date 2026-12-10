// Pure theme parameter resolution (no DB imports, safe for direct unit tests).
export type Palette = { paper: string; ink: string; rule: string; hair: string; muted: string; accent: string };
export const PAPERS: Record<string, Palette> = {
  cream: { paper: "#f4f1e9", ink: "#1a1814", rule: "#cfc7b5", hair: "#e3dccb", muted: "#5c574c", accent: "#9a3b2e" },
  crisp: { paper: "#fdfcf9", ink: "#14110d", rule: "#d8d2c4", hair: "#ece8df", muted: "#6a6458", accent: "#8a2f24" },
  sepia: { paper: "#efe6d2", ink: "#2a2418", rule: "#cdbfa3", hair: "#e0d5bd", muted: "#6b5f47", accent: "#8a4a2e" },
  ink: { paper: "#15140f", ink: "#ece8df", rule: "#3a362c", hair: "#2a271f", muted: "#9a9384", accent: "#d98a5b" },
};
export const DENSITY: Record<string, string> = { airy: "1.18", normal: "1", dense: "0.82" };
export const FONTS: Record<string, string> = {
  serif: "Georgia,'Times New Roman',serif",
  blackletter: "'UnifrakturMaguntia',Georgia,serif",
  slab: "'Rockwell','Roboto Slab',Georgia,serif",
};

export function resolveTheme(sp: Record<string, string | string[] | undefined>) {
  const pick = (v: string | string[] | undefined, env: string | undefined, def: string, keys: string[]) => {
    const first = Array.isArray(v) ? (v[0] ?? "") : (v ?? "");
    return first && keys.includes(first) ? first : env && keys.includes(env) ? env : def;
  };
  const p = PAPERS[pick(sp.paper, process.env.NEWS_PAPER, "cream", Object.keys(PAPERS))];
  const s = DENSITY[pick(sp.density, process.env.NEWS_DENSITY, "normal", Object.keys(DENSITY))];
  const mastFont = FONTS[pick(sp.font, process.env.NEWS_FONT, "serif", Object.keys(FONTS))];
  const masthead = process.env.NEWS_MASTHEAD || "The World Brief";
  return { p, s, mastFont, masthead };
}

export function rootVars(t: ReturnType<typeof resolveTheme>) {
  return (
    `:root{--paper:${t.p.paper};--ink:${t.p.ink};--rule:${t.p.rule};--hair:${t.p.hair};` +
    `--muted:${t.p.muted};--accent:${t.p.accent};--s:${t.s};--mast:${t.mastFont};}`
  );
}
