/* Progressive-enhancement device-local reading preferences, bookmarks & resume (#41).
 * Zero network requests, zero tracking, zero user accounts. Fully functional without JS. */
(function () {
  "use strict";

  const STORAGE_KEY = "worldnews.reader.v1";
  const VALID_PAPERS = new Set(["cream", "white", "sepia", "night"]);
  const VALID_DENSITIES = new Set(["compact", "comfortable", "spacious"]);
  const VALID_FONTS = new Set(["editorial", "serif", "sans"]);
  const VALID_SIZES = new Set(["normal", "large", "xlarge"]);
  const MAX_BOOKMARKS = 200;

  function storageAvailable() {
    try {
      const test = "__wn_test__";
      window.localStorage.setItem(test, "1");
      window.localStorage.removeItem(test);
      return true;
    } catch (_e) {
      return false;
    }
  }

  function defaultState() {
    return {
      version: 1,
      prefs: {},
      bookmarks: {},
      positions: {}
    };
  }

  function validateState(raw) {
    if (!raw || typeof raw !== "object" || raw.version !== 1) return null;
    const out = defaultState();
    if (raw.prefs && typeof raw.prefs === "object") {
      if (VALID_PAPERS.has(raw.prefs.paper)) out.prefs.paper = raw.prefs.paper;
      if (VALID_DENSITIES.has(raw.prefs.density)) out.prefs.density = raw.prefs.density;
      if (VALID_FONTS.has(raw.prefs.font)) out.prefs.font = raw.prefs.font;
      if (VALID_SIZES.has(raw.prefs.textSize)) out.prefs.textSize = raw.prefs.textSize;
    }
    if (raw.bookmarks && typeof raw.bookmarks === "object") {
      const entries = Object.entries(raw.bookmarks).slice(0, MAX_BOOKMARKS);
      for (const [id, item] of entries) {
        if (typeof id !== "string" || !id || id.length > 200 || /[\/\\\s]/.test(id)) continue;
        if (!item || typeof item !== "object" || typeof item.title !== "string") continue;
        out.bookmarks[id] = {
          title: item.title.slice(0, 300),
          revisionId: typeof item.revisionId === "string" ? item.revisionId.slice(0, 200) : "",
          savedAt: typeof item.savedAt === "string" ? item.savedAt.slice(0, 64) : ""
        };
      }
    }
    if (raw.positions && typeof raw.positions === "object") {
      const entries = Object.entries(raw.positions).slice(0, MAX_BOOKMARKS);
      for (const [id, pos] of entries) {
        if (typeof id !== "string" || !id || id.length > 200 || /[\/\\\s]/.test(id)) continue;
        if (!pos || typeof pos !== "object" || typeof pos.ratio !== "number") continue;
        const ratio = Math.max(0, Math.min(1, pos.ratio));
        out.positions[id] = {
          revisionId: typeof pos.revisionId === "string" ? pos.revisionId.slice(0, 200) : "",
          ratio: ratio,
          savedAt: typeof pos.savedAt === "string" ? pos.savedAt.slice(0, 64) : ""
        };
      }
    }
    return out;
  }

  const canStore = storageAvailable();

  function loadState() {
    if (!canStore) return defaultState();
    try {
      const text = window.localStorage.getItem(STORAGE_KEY);
      if (!text) return defaultState();
      return validateState(JSON.parse(text)) || defaultState();
    } catch (_e) {
      return defaultState();
    }
  }

  function saveState(state) {
    if (!canStore) return false;
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
      return true;
    } catch (_e) {
      return false;
    }
  }

  function applyPrefs(prefs) {
    const root = document.documentElement;
    if (prefs.paper && VALID_PAPERS.has(prefs.paper)) root.dataset.paper = prefs.paper;
    if (prefs.density && VALID_DENSITIES.has(prefs.density)) root.dataset.density = prefs.density;
    if (prefs.font && VALID_FONTS.has(prefs.font)) root.dataset.font = prefs.font;
    if (prefs.textSize && VALID_SIZES.has(prefs.textSize)) {
      if (prefs.textSize === "normal") {
        delete root.dataset.textSize;
      } else {
        root.dataset.textSize = prefs.textSize;
      }
    }
  }

  let state = loadState();
  // Respect explicit query-string theme overrides first; otherwise apply local device preferences.
  const params = new URLSearchParams(window.location.search);
  const effective = Object.assign({}, state.prefs);
  if (params.has("paper")) delete effective.paper;
  if (params.has("density")) delete effective.density;
  if (params.has("font")) delete effective.font;
  applyPrefs(effective);

  function announce(el, text) {
    if (!el) return;
    el.textContent = text;
  }

  function initControls() {
    const status = document.getElementById("reader-prefs-status");
    const paperSel = document.getElementById("pref-paper");
    const sizeSel = document.getElementById("pref-size");
    const densitySel = document.getElementById("pref-density");
    const fontSel = document.getElementById("pref-font");
    const resetBtn = document.getElementById("pref-reset");
    const exportBtn = document.getElementById("pref-export");
    const importInput = document.getElementById("pref-import");
    const bookmarkList = document.getElementById("local-bookmarks-list");

    if (!canStore && status) {
      announce(status, "Stockage local indisponible (navigation privée ou bloqué). Les réglages ne seront pas mémorisés.");
    }

    if (paperSel) {
      paperSel.value = state.prefs.paper || document.documentElement.dataset.paper || "cream";
      paperSel.addEventListener("change", function () {
        if (!VALID_PAPERS.has(paperSel.value)) return;
        state.prefs.paper = paperSel.value;
        applyPrefs(state.prefs);
        saveState(state);
        announce(status, "Thème local mis à jour.");
      });
    }
    if (sizeSel) {
      sizeSel.value = state.prefs.textSize || "normal";
      sizeSel.addEventListener("change", function () {
        if (!VALID_SIZES.has(sizeSel.value)) return;
        state.prefs.textSize = sizeSel.value;
        applyPrefs(state.prefs);
        saveState(state);
        announce(status, "Taille de texte locale mise à jour.");
      });
    }
    if (densitySel) {
      densitySel.value = state.prefs.density || document.documentElement.dataset.density || "comfortable";
      densitySel.addEventListener("change", function () {
        if (!VALID_DENSITIES.has(densitySel.value)) return;
        state.prefs.density = densitySel.value;
        applyPrefs(state.prefs);
        saveState(state);
        announce(status, "Densité locale mise à jour.");
      });
    }
    if (fontSel) {
      fontSel.value = state.prefs.font || document.documentElement.dataset.font || "editorial";
      fontSel.addEventListener("change", function () {
        if (!VALID_FONTS.has(fontSel.value)) return;
        state.prefs.font = fontSel.value;
        applyPrefs(state.prefs);
        saveState(state);
        announce(status, "Police locale mise à jour.");
      });
    }

    function renderBookmarks() {
      if (!bookmarkList) return;
      bookmarkList.textContent = "";
      const entries = Object.entries(state.bookmarks);
      if (entries.length === 0) {
        const li = document.createElement("li");
        li.textContent = "Aucun favori enregistré sur cet appareil.";
        bookmarkList.appendChild(li);
        return;
      }
      for (const [id, item] of entries) {
        const li = document.createElement("li");
        const a = document.createElement("a");
        a.href = "/story/" + encodeURIComponent(id);
        a.textContent = item.title || id;
        li.appendChild(a);
        const del = document.createElement("button");
        del.type = "button";
        del.className = "btn-secondary";
        del.textContent = "Retirer";
        del.setAttribute("aria-label", "Retirer le favori " + (item.title || id));
        del.addEventListener("click", function () {
          delete state.bookmarks[id];
          delete state.positions[id];
          saveState(state);
          renderBookmarks();
          syncArticleBookmarkButton();
          announce(status, "Favori retiré localement.");
        });
        li.appendChild(document.createTextNode(" "));
        li.appendChild(del);
        bookmarkList.appendChild(li);
      }
    }

    if (resetBtn) {
      resetBtn.addEventListener("click", function () {
        state = defaultState();
        if (canStore) {
          try { window.localStorage.removeItem(STORAGE_KEY); } catch (_e) {}
        }
        delete document.documentElement.dataset.textSize;
        document.documentElement.dataset.paper = "cream";
        document.documentElement.dataset.density = "comfortable";
        document.documentElement.dataset.font = "editorial";
        if (paperSel) paperSel.value = "cream";
        if (sizeSel) sizeSel.value = "normal";
        if (densitySel) densitySel.value = "comfortable";
        if (fontSel) fontSel.value = "editorial";
        renderBookmarks();
        syncArticleBookmarkButton();
        announce(status, "Préférences, favoris et positions locales effacés.");
      });
    }

    if (exportBtn) {
      exportBtn.addEventListener("click", function () {
        const blob = new Blob([JSON.stringify(state, null, 2)], { type: "application/json" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = "world-news-preferences.json";
        a.click();
        setTimeout(function () { URL.revokeObjectURL(url); }, 1000);
        announce(status, "Export JSON local généré.");
      });
    }

    if (importInput) {
      importInput.addEventListener("change", function () {
        const file = importInput.files && importInput.files[0];
        if (!file) return;
        if (file.size > 262144) {
          announce(status, "Import refusé : fichier trop volumineux (max 256 Ko).");
          importInput.value = "";
          return;
        }
        const reader = new FileReader();
        reader.onload = function () {
          try {
            const parsed = JSON.parse(String(reader.result || ""));
            const validated = validateState(parsed);
            if (!validated) {
              announce(status, "Import refusé : format JSON non conforme au schéma v1.");
              return;
            }
            state = validated;
            applyPrefs(state.prefs);
            saveState(state);
            renderBookmarks();
            syncArticleBookmarkButton();
            announce(status, "Préférences et favoris importés sur cet appareil.");
          } catch (_e) {
            announce(status, "Import refusé : JSON invalide.");
          } finally {
            importInput.value = "";
          }
        };
        reader.readAsText(file);
      });
    }

    // Article-specific bookmark and revision-aware resume support.
    const articleEl = document.querySelector("article[data-story-id]");
    const bookmarkBtn = document.getElementById("article-bookmark-btn");
    const resumeBanner = document.getElementById("article-resume-banner");

    function syncArticleBookmarkButton() {
      if (!articleEl || !bookmarkBtn) return;
      const storyId = articleEl.dataset.storyId;
      const saved = Boolean(state.bookmarks[storyId]);
      bookmarkBtn.setAttribute("aria-pressed", saved ? "true" : "false");
      bookmarkBtn.textContent = saved ? "Retirer des favoris locaux" : "Enregistrer dans les favoris locaux";
    }

    if (articleEl) {
      const storyId = articleEl.dataset.storyId;
      const revId = articleEl.dataset.revisionId || "";
      const storyTitle = articleEl.dataset.storyTitle || document.title;

      if (bookmarkBtn) {
        bookmarkBtn.hidden = false;
        syncArticleBookmarkButton();
        bookmarkBtn.addEventListener("click", function () {
          if (state.bookmarks[storyId]) {
            delete state.bookmarks[storyId];
            announce(status, "Article retiré des favoris locaux.");
          } else {
            state.bookmarks[storyId] = {
              title: storyTitle.slice(0, 300),
              revisionId: revId,
              savedAt: new Date().toISOString()
            };
            announce(status, "Article enregistré dans les favoris locaux.");
          }
          saveState(state);
          syncArticleBookmarkButton();
          renderBookmarks();
        });
      }

      // Revision-aware resume: never jump blindly when an article has been revised!
      const savedPos = state.positions[storyId];
      if (savedPos && resumeBanner && savedPos.ratio > 0.08 && savedPos.ratio < 0.95) {
        resumeBanner.hidden = false;
        resumeBanner.textContent = "";
        if (savedPos.revisionId && revId && savedPos.revisionId !== revId) {
          const msg = document.createElement("span");
          msg.textContent = "Cet article a été révisé depuis votre dernière lecture : la position précédente n’a pas été restaurée automatiquement. ";
          resumeBanner.appendChild(msg);
          const clearPos = document.createElement("button");
          clearPos.type = "button";
          clearPos.className = "btn-secondary";
          clearPos.textContent = "Effacer l’ancienne position";
          clearPos.addEventListener("click", function () {
            delete state.positions[storyId];
            saveState(state);
            resumeBanner.hidden = true;
          });
          resumeBanner.appendChild(clearPos);
        } else {
          const pct = Math.round(savedPos.ratio * 100);
          const msg = document.createElement("span");
          msg.textContent = "Reprise locale disponible (environ " + pct + " % de lecture). ";
          resumeBanner.appendChild(msg);
          const go = document.createElement("button");
          go.type = "button";
          go.className = "btn-primary";
          go.textContent = "Reprendre la lecture";
          go.addEventListener("click", function () {
            const maxScroll = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
            window.scrollTo({ top: Math.round(maxScroll * savedPos.ratio), behavior: "auto" });
            resumeBanner.hidden = true;
          });
          resumeBanner.appendChild(go);
        }
      }

      let scrollTimer = null;
      window.addEventListener("scroll", function () {
        if (scrollTimer) return;
        scrollTimer = setTimeout(function () {
          scrollTimer = null;
          const maxScroll = Math.max(1, document.documentElement.scrollHeight - window.innerHeight);
          const ratio = Math.max(0, Math.min(1, window.scrollY / maxScroll));
          if (ratio > 0.08) {
            state.positions[storyId] = {
              revisionId: revId,
              ratio: Number(ratio.toFixed(3)),
              savedAt: new Date().toISOString()
            };
            saveState(state);
          }
        }, 500);
      }, { passive: true });
    }

    // Graceful cleanup banner on withdrawn (410) pages if bookmarked locally.
    const withdrawnMarker = document.querySelector("[data-withdrawn-story-id]");
    if (withdrawnMarker) {
      const sid = withdrawnMarker.dataset.withdrawnStoryId;
      if (state.bookmarks[sid] || state.positions[sid]) {
        delete state.positions[sid];
        saveState(state);
        if (status) {
          announce(status, "Position de lecture locale effacée pour cet article retiré.");
        }
      }
    }

    // Print buttons for A4 / Letter without requiring server-side PDF rendering.
    document.querySelectorAll("[data-print-size]").forEach(function (btn) {
      btn.hidden = false;
      btn.addEventListener("click", function () {
        const size = btn.dataset.printSize === "letter" ? "letter" : "a4";
        document.documentElement.dataset.printSize = size;
        window.print();
      });
    });

    renderBookmarks();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initControls);
  } else {
    initControls();
  }
})();
