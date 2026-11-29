const API_BASE = "";
const GATEWAY_API_KEY = "TubesPF-demo-key";
const SLOTS = 24;

const PARAM = {
  moisture:    { label: "Kelembapan tanah", unit: "%",     dec: 0, field: "moisture_pct",  color: "#5f8f4a", lowWarn: 55,   lowBad: 40,   highWarn: 80, highBad: 90 },
  temperature: { label: "Suhu tanah",       unit: "°C",    dec: 1, field: "temperature_c", color: "#c47f1a", lowWarn: null, lowBad: null, highWarn: 31, highBad: 35 },
  ph:          { label: "pH tanah",         unit: "",      dec: 1, field: "ph",            color: "#7a5a44", lowWarn: null, lowBad: null, highWarn: 5,  highBad: 6 },
  ec:          { label: "EC tanah",         unit: "mS/cm", dec: 2, field: "ec_ms_cm",      color: "#2c6e8f", lowWarn: null, lowBad: null, highWarn: 1.5, highBad: 3 },
};
const LEVEL = ["Aman", "Waspada", "Bahaya"];
const ALERT_NAME = ["Info", "Waspada", "Bahaya"];
const ALERT_LEVEL = { info: 0, warning: 1, critical: 2 };
const LC = ["#5f8f4a", "#d49a1f", "#c0392b"];
const PC = ["#2f5d3a", "#c47f1a", "#2c6e8f", "#7a5a44"];
const STATUS = {
  online:  { cls: "l0", text: "Online" },
  stale:   { cls: "l1", text: "Tertunda" },
  offline: { cls: "l2", text: "Offline" },
  no_data: { cls: "ln", text: "Belum ada data" },
};

// Fungsi murni klasifikasi ambang visualisasi (Modul 3)
function levelOf(k, v) {
  const c = PARAM[k];
  if ((c.highBad != null && v > c.highBad) || (c.lowBad != null && v < c.lowBad)) return 2;
  if ((c.highWarn != null && v > c.highWarn) || (c.lowWarn != null && v < c.lowWarn)) return 1;
  return 0;
}

/* UTIL */
const $ = (id) => document.getElementById(id);
const state = {
  token: null,
  user: null,
  data: null,
  m2: null,
  petak: "all",
  param: "moisture",
  done: new Set(),
  evtSeq: 1,
  pollTimer: null,
};
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const has = (v) => v !== null && v !== undefined;
const fmt = (k, v) => (has(v) ? v.toFixed(PARAM[k].dec).replace(".", ",") + (PARAM[k].unit ? " " + PARAM[k].unit : "") : "-");
const fmtU = (k, v) => (has(v) ? v.toFixed(PARAM[k].dec).replace(".", ",") + (PARAM[k].unit ? `<small class="u"> ${PARAM[k].unit}</small>` : "") : "-");
const tag = (cls, text) => `<span class="tag ${cls}">${esc(text)}</span>`;
const levelTag = (l) => tag("l" + l, LEVEL[l]);
const firstNN = (a) => a.find(has);
const lastNN = (a) => [...a].reverse().find(has);
const nama = (p) => p.plot.name;
const aktif = () => (state.petak === "all" ? state.data.plots : state.data.plots.filter((p) => p.plot.plot_id === state.petak));
const warnaPetak = (p) => PC[state.data.plots.indexOf(p) % PC.length];
const nilaiTerbaru = (p, k) => (p.latest ? p.latest[PARAM[k].field] : null);
const rataList = (xs) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null);
const rataSeri = (list, k) =>
  Array.from({ length: SLOTS }, (_, i) => rataList(list.map((p) => p.series[k][i]).filter(has)));

const lalu = (iso) => {
  if (!iso) return "belum pernah";
  const m = Math.max(0, Math.round((Date.now() - new Date(iso)) / 60000));
  if (m < 1) return "baru saja";
  if (m < 60) return m + " menit lalu";
  if (m < 48 * 60) return Math.round(m / 60) + " jam lalu";
  return Math.round(m / 1440) + " hari lalu";
};
const waktu = (iso) => new Date(iso).toLocaleString("id-ID", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });
const kunciAlert = (a) => a.ts + "|" + a.plot_id + "|" + a.message;

function authHeaders() {
  return {
    "Content-Type": "application/json",
    "Authorization": `Bearer ${state.token}`,
  };
}

function setBannerBox(elId, text, kind) {
  const el = $(elId);
  if (!el) return;
  el.hidden = !text;
  el.className = "banner" + (kind ? " " + kind : "");
  el.textContent = text || "";
}

/* ==================== AUTENTIKASI BACKEND (MODUL 2) ==================== */
function terapkanPeranUI() {
  const isAdmin = state.user && state.user.role === "Admin";
  document.querySelectorAll(".m2-admin-only").forEach((el) => {
    el.hidden = !isAdmin;
  });
  if (state.user) {
    const roleLabel =
      state.user.role === "Admin"
        ? "Admin (Akses Penuh)"
        : state.user.role === "Operator"
          ? "Operator (Petani)"
          : "Viewer (Hanya Baca)";
    $("sideUserName").textContent = state.user.username;
    $("sideUserRole").textContent = roleLabel;
    $("mobUserLabel").textContent = `${state.user.username} · ${state.user.role}`;
  }
  bangunMenuMobile();
}

async function doLogin() {
  const username = $("loginUser").value.trim();
  const password = $("loginPass").value;
  setBannerBox("loginBanner", "", "");

  try {
    const r = await fetch(`${API_BASE}/api/auth/login`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username, password }),
    });
    const data = await r.json();
    if (r.ok && data.success && data.token) {
      state.token = data.token;
      state.user = data.user;
      state.petak = "all";
      $("loginGate").hidden = true;
      $("appShell").hidden = false;
      terapkanPeranUI();
      await muat(false);
      if (state.pollTimer) clearInterval(state.pollTimer);
      state.pollTimer = setInterval(() => muat(true), 60000);
    } else {
      setBannerBox("loginBanner", data.message || "Username atau password salah", "err");
    }
  } catch (err) {
    setBannerBox("loginBanner", `Gagal terhubung ke server: ${err.message}`, "err");
  }
}

async function doLogout() {
  if (state.token) {
    try {
      await fetch(`${API_BASE}/api/auth/logout`, {
        method: "POST",
        headers: { "Authorization": `Bearer ${state.token}` },
      });
    } catch (_) {}
  }
  if (state.pollTimer) {
    clearInterval(state.pollTimer);
    state.pollTimer = null;
  }
  state.token = null;
  state.user = null;
  state.data = null;
  state.m2 = null;
  $("appShell").hidden = true;
  $("loginGate").hidden = false;
  setBannerBox("petakActionMsg", "", "");
  setBannerBox("userActionMsg", "", "");
  setBannerBox("gwNetMsg", "", "");
  setBannerBox("gwSimMsg", "", "");
}

/* ==================== PENGAMBILAN DATA BACKEND TEROTORISASI ==================== */
async function ambilData(jam) {
  const [rOv, rM2] = await Promise.all([
    fetch(`${API_BASE}/api/v1/overview?hours=${jam}&slots=${SLOTS}`, {
      headers: { "Authorization": `Bearer ${state.token}` },
    }),
    fetch(`${API_BASE}/api/state`, {
      headers: { "Authorization": `Bearer ${state.token}` },
    }),
  ]);
  if (rOv.status === 401 || rM2.status === 401) {
    await doLogout();
    throw new Error("Sesi login telah berakhir, silakan masuk kembali");
  }
  if (!rOv.ok || !rM2.ok) {
    throw new Error(`Gagal memuat data (kode ${rOv.status}/${rM2.status})`);
  }
  return { overview: await rOv.json(), m2: await rM2.json() };
}

/* ==================== KOMPONEN VISUAL LISA (MODUL 3) ==================== */
function spark(arr, color) {
  const pts = arr.map((v, i) => [i, v]).filter(([, v]) => has(v));
  if (pts.length < 2) return `<svg viewBox="0 0 120 36" width="120" height="36" preserveAspectRatio="none" aria-hidden="true"></svg>`;
  const vals = pts.map(([, v]) => v), min = Math.min(...vals), max = Math.max(...vals), W = 120, H = 36, r = max - min || 1;
  const line = pts.map(([i, v]) => `${(i / (arr.length - 1)) * W},${H - 4 - ((v - min) / r) * (H - 8)}`).join(" ");
  return `<svg viewBox="0 0 ${W} ${H}" width="120" height="36" preserveAspectRatio="none" aria-hidden="true"><polyline points="${line}" fill="none" stroke="${color}" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round"/></svg>`;
}

function gauge(v) {
  if (!has(v)) return `<svg class="gauge" viewBox="0 0 120 76" role="img" aria-label="Belum ada data kelembapan"><text x="60" y="48" text-anchor="middle" font-size="12" fill="#5f6b60" style="fill:#5f6b60">Belum ada data</text></svg>`;
  const lvl = levelOf("moisture", v), f = Math.min(1, Math.max(0, v / 100)), L = Math.PI * 50;
  return `<svg class="gauge" viewBox="0 0 120 76" role="img" aria-label="Kelembapan ${fmt("moisture", v)}, ${LEVEL[lvl]}">
    <path d="M10 62 A50 50 0 0 1 110 62" fill="none" stroke="#dde1d6" stroke-width="12" stroke-linecap="round"/>
    <path d="M10 62 A50 50 0 0 1 110 62" fill="none" stroke="${LC[lvl]}" stroke-width="12" stroke-linecap="round" stroke-dasharray="${f * L} ${L}"/>
    <text x="60" y="56" text-anchor="middle" font-size="18" font-weight="700">${v.toFixed(0)}</text>
    <text x="60" y="71" text-anchor="middle" font-size="9" fill="#5f6b60" style="fill:#5f6b60">% kelembapan</text></svg>`;
}

function tampilkanBanner(teks, galat) {
  const b = $("banner");
  b.hidden = !teks;
  b.className = "banner" + (galat ? " err" : "");
  b.textContent = teks || "";
}

function renderPilihan() {
  if (state.petak !== "all" && !state.data.plots.some((p) => p.plot.plot_id === state.petak)) state.petak = "all";
  $("selPetak").innerHTML = `<option value="all">Semua petak (${state.data.plots.length})</option>` + state.data.plots.map((p) => `<option value="${esc(p.plot.plot_id)}">${esc(nama(p))}</option>`).join("");
  $("selPetak").value = state.petak;
  const opts = Object.entries(PARAM).map(([k, v]) => `<option value="${k}">${v.label}</option>`).join("");
  if (!$("selParam").options.length) $("selParam").innerHTML = opts;
  renderChips();
  $("batas").textContent = "Batas status sementara: " + Object.values(PARAM).map((c) => {
    const t = [];
    if (c.lowBad != null) t.push(`< ${c.lowBad} bahaya`);
    if (c.lowWarn != null) t.push(`< ${c.lowWarn} waspada`);
    if (c.highWarn != null) t.push(`> ${c.highWarn} waspada`);
    if (c.highBad != null) t.push(`> ${c.highBad} bahaya`);
    return `${c.label} (${t.join(", ")})`;
  }).join("; ") + ". Validasi edge aktif di Modul 2.";
}

function renderChips() {
  const h = Object.entries(PARAM).map(([k, v]) => `<button type="button" role="tab" data-p="${k}" aria-selected="${k === state.param}">${v.label}</button>`).join("");
  document.querySelectorAll(".chips").forEach((c) => (c.innerHTML = h));
}

const HERO_C = ["#a8d48f", "#f2c660", "#ff9a8a"];
const HERO_ICO = [
  '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M8 12.5l2.7 2.7L16 9.5"/></svg>',
  '<svg viewBox="0 0 24 24"><path d="M12 3l10 18H2z"/><path d="M12 10v4M12 17.5v.5"/></svg>',
  '<svg viewBox="0 0 24 24"><path d="M12 3l10 18H2z"/><path d="M12 10v4M12 17.5v.5"/></svg>',
];

function renderHero() {
  const list = aktif(), cnt = [0, 0, 0], isu = [];
  list.forEach((p) => Object.keys(PARAM).forEach((k) => {
    const v = nilaiTerbaru(p, k); if (!has(v)) return;
    const l = levelOf(k, v); cnt[l]++;
    if (l > 0) isu.push({ l, t: `${nama(p)} · ${PARAM[k].label}` });
  }));
  const tot = cnt[0] + cnt[1] + cnt[2];
  const online = list.filter((p) => p.health && p.health.status === "online").length;
  const nmP = Object.fromEntries(state.data.plots.map((p) => [p.plot.plot_id, nama(p)]));

  const ak = state.data.alerts
    .filter((a) => ALERT_LEVEL[a.level] >= 1 && (state.petak === "all" || a.plot_id === state.petak) && !state.done.has(kunciAlert(a)))
    .sort((a, b) => new Date(b.ts) - new Date(a.ts));
  const aBahaya = ak.filter((a) => a.level === "critical"), aWasp = ak.filter((a) => a.level === "warning"), nAlert = ak.length;
  const worst = Math.max(cnt[2] ? 2 : cnt[1] ? 1 : 0, aBahaya.length ? 2 : aWasp.length ? 1 : 0);
  const ringkas = (arr) => `${nmP[arr[0].plot_id] || "Petak"}: ${arr[0].message}` + (arr.length > 1 ? ` +${arr.length - 1} lainnya` : "");
  const isuTeks = (lv) => { const ss = isu.filter((x) => x.l === lv); return ss.slice(0, 2).map((x) => x.t).join(", ") + (ss.length > 2 ? ` +${ss.length - 2} lainnya` : ""); };
  let judul, sub;
  if (!tot && !worst) { judul = "Belum ada pembacaan"; sub = "Menunggu data dari sensor"; }
  else if (!worst) { judul = "Semua kondisi aman"; sub = `${list.length} petak dipantau · ${$("periodTxt").textContent}`; }
  else if (cnt[2]) { judul = `${cnt[2]} pembacaan dalam bahaya`; sub = isuTeks(2); }
  else if (aBahaya.length) { judul = `${aBahaya.length} peringatan bahaya belum ditangani`; sub = ringkas(aBahaya) + (cnt[1] ? ` · ${cnt[1]} pembacaan waspada` : ""); }
  else if (cnt[1]) { judul = `${cnt[1]} pembacaan perlu diwaspadai`; sub = isuTeks(1) + (aWasp.length ? ` · ${aWasp.length} peringatan waspada` : ""); }
  else { judul = `${aWasp.length} peringatan waspada belum ditangani`; sub = ringkas(aWasp); }
  const warna = tot || worst ? HERO_C[worst] : "#c9cfc2";
  $("hero").innerHTML = `<div class="top"><div class="ico" style="color:${warna}">${HERO_ICO[worst]}</div>
    <div><h2>${esc(judul)}</h2><p>${esc(sub)}</p></div></div>
    <div class="stats"><div class="st"><b>${online}/${list.length}</b><span>Petak online</span></div>
    <div class="st"><b>${nAlert}</b><span>Peringatan aktif</span></div>
    <div class="st"><b>${cnt[0]}/${tot}</b><span>Pembacaan aman</span></div></div>`;
}

function renderKpi() {
  const list = aktif();
  $("kpi").innerHTML = Object.keys(PARAM).map((k) => {
    const s = rataSeri(list, k), now = rataList(list.map((p) => nilaiTerbaru(p, k)).filter(has));
    if (!has(now)) return `<div class="k" style="--c:#b8bdb0"><small>${PARAM[k].label}</small><div class="big">-</div>${spark(s, PARAM[k].color)}<div class="foot"><span>Belum ada data</span>${tag("ln", "Tidak ada data")}</div></div>`;
    const lv = levelOf(k, now), a = firstNN(s), b = lastNN(s), d = has(a) && has(b) ? b - a : null;
    const sel = d === null ? "Perubahan belum bisa dihitung" : `${d >= 0 ? "▲" : "▼"} ${Math.abs(d).toFixed(PARAM[k].dec).replace(".", ",")} sejak awal rentang`;
    return `<div class="k" style="--c:${LC[lv]}"><small>${PARAM[k].label}</small><div class="big">${fmtU(k, now)}</div>${spark(s, PARAM[k].color)}<div class="foot"><span>${sel}</span>${levelTag(lv)}</div></div>`;
  }).join("");
}

/* ==================== PETAK & PERANGKAT (UI LISA + KONTROL RBAC M2) ==================== */
function renderPetak() {
  const devs = (state.m2 && state.m2.devices) || [];
  const users = (state.m2 && state.m2.users) || [];
  const role = state.user ? state.user.role : "Viewer";

  $("petakList").innerHTML = state.data.plots.map((p, i) => {
    const m = p.plot, h = p.health, st = STATUS[h.status] || STATUS.no_data, skor = Math.round(h.score * 100);
    const bc = skor < 40 ? LC[2] : skor < 70 ? LC[1] : LC[0];
    const lok = has(m.latitude) && has(m.longitude) ? `${m.latitude}, ${m.longitude}` : "lokasi belum diisi";
    const info = [m.plant ? "tanaman: " + m.plant : null, has(m.area_ha) ? m.area_ha + " ha" : null].filter(Boolean).join(" · ");
    const dev = devs.find((d) => d.plot && d.plot.plot_id === m.plot_id);

    let m2ControlsHtml = "";
    if (dev && role === "Operator") {
      // OPERATOR (PETANI): Hanya bisa mengatur interval perangkat miliknya sendiri
      m2ControlsHtml = `
        <div class="m2-dev-ctrl">
          <div>Perangkat: <span class="m2-code">${esc(dev.id)}</span> &middot; Interval: <b>${dev.sampling_interval_sec}s</b></div>
          <div class="m2-dev-row">
            <input type="number" min="5" id="intv-${esc(dev.id)}" value="${dev.sampling_interval_sec}" aria-label="Interval sampling detik" />
            <button type="button" class="primary" data-save-interval="${esc(dev.id)}">Simpan Interval (s)</button>
          </div>
        </div>`;
    } else if (dev && role === "Admin") {
      // ADMIN: Melihat token, pemilik, ubah interval, pindah pemilik, & hapus perangkat
      const ownerOpts = users.map((u) => `<option value="${esc(u.username)}" ${u.username === dev.owner ? "selected" : ""}>${esc(u.username)} (${esc(u.role)})</option>`).join("");
      m2ControlsHtml = `
        <div class="m2-dev-ctrl">
          <div>Perangkat: <span class="m2-code">${esc(dev.id)}</span> &middot; Pemilik: <b>${esc(dev.owner || "-")}</b></div>
          <div>Token: <span class="m2-code">${esc(dev.device_token || "-")}</span></div>
          <div class="m2-dev-row">
            <input type="number" min="5" id="intv-${esc(dev.id)}" value="${dev.sampling_interval_sec}" aria-label="Interval sampling detik" />
            <button type="button" class="primary" data-save-interval="${esc(dev.id)}">Ubah Interval (s)</button>
          </div>
          <div class="m2-dev-row">
            <select id="own-${esc(dev.id)}" aria-label="Pemilik baru">${ownerOpts}</select>
            <button type="button" class="ghost" data-save-owner="${esc(dev.id)}">Pindah Pemilik</button>
            <button type="button" class="danger" data-del-dev="${esc(dev.id)}">Hapus</button>
          </div>
        </div>`;
    } else if (dev && role === "Viewer") {
      // VIEWER: 100% Read-Only, hanya menampilkan info perangkat & interval tanpa tombol/input
      m2ControlsHtml = `
        <div class="m2-dev-ctrl">
          <div>Perangkat: <span class="m2-code">${esc(dev.id)}</span> &middot; Interval: <b>${dev.sampling_interval_sec}s</b> (Read-Only)</div>
        </div>`;
    }

    return `<div class="pk"><div class="head"><span class="num">${i + 1}</span><b>${esc(m.name)}</b>${tag(st.cls, st.text)}</div>
      <div class="loc">${esc(lok)}${info ? " · " + esc(info) : ""}</div>
      ${gauge(nilaiTerbaru(p, "moisture"))}
      <div class="meta"><span>Data terakhir ${esc(lalu(h.last_seen))} · ${h.sample_count} sampel · ${Math.round(h.unusable_ratio * 100)}% bermasalah · ${h.gap_count} jeda</span>
      <div class="batt" role="img" aria-label="Skor kesehatan sensor ${skor}%"><i style="width:${skor}%;background:${bc}"></i></div><span>Skor kesehatan sensor ${skor}%</span></div>
      ${m2ControlsHtml}</div>`;
  }).join("");
}

function renderGrafik() {
  const cv = $("chart"), dpr = window.devicePixelRatio || 1, W = cv.clientWidth, H = cv.clientWidth < 520 ? 230 : 280, k = state.param, c = PARAM[k];
  if (W <= 0) return;
  cv.width = W * dpr; cv.height = H * dpr;
  const g = cv.getContext("2d"); g.scale(dpr, dpr); g.clearRect(0, 0, W, H);
  const list = aktif(), batas = [[c.lowBad, LC[2], "Bahaya"], [c.lowWarn, LC[1], "Waspada"], [c.highWarn, LC[1], "Waspada"], [c.highBad, LC[2], "Bahaya"]].filter(([v]) => v != null);
  const data = list.flatMap((p) => p.series[k]).filter(has);
  $("legend").innerHTML = list.map((p) => `<span><i style="background:${warnaPetak(p)}"></i>${esc(nama(p))}</span>`).join("") + `<span>${c.label}${c.unit ? " (" + c.unit + ")" : ""}</span>`;
  if (!data.length) { g.fillStyle = "#5f6b60"; g.font = "14px system-ui"; g.textAlign = "center"; g.fillText("Belum ada data pada rentang ini", W / 2, H / 2); return; }
  const all = data.concat(batas.map(([v]) => v));
  let min = Math.min(...all), max = Math.max(...all); const pad = (max - min) * 0.1 || 1; min -= pad; max += pad;
  const L = 48, R = 12, T = 12, B = 28, w = W - L - R, h = H - T - B;
  const X = (i) => L + (i / (SLOTS - 1)) * w, Y = (v) => T + (1 - (v - min) / (max - min)) * h;
  g.font = "12px system-ui"; g.lineWidth = 1;
  for (let i = 0; i <= 3; i++) {
    const v = min + ((max - min) * i) / 3, y = Y(v);
    g.strokeStyle = "#dde1d6"; g.beginPath(); g.moveTo(L, y); g.lineTo(W - R, y); g.stroke();
    g.fillStyle = "#5f6b60"; g.textAlign = "right"; g.fillText(v.toFixed(c.dec), L - 6, y + 4);
  }
  batas.forEach(([v, col, t]) => {
    g.setLineDash([6, 4]); g.strokeStyle = col; g.beginPath(); g.moveTo(L, Y(v)); g.lineTo(W - R, Y(v)); g.stroke();
    g.setLineDash([]); g.fillStyle = col; g.textAlign = "left"; g.fillText(t, L + 6, Y(v) - 5);
  });
  g.fillStyle = "#5f6b60"; g.textAlign = "center";
  [0, 0.5, 1].forEach((f) => { const t = Math.round(state.data.hours * (1 - f)); g.fillText(f === 1 ? "Kini" : "-" + (t >= 48 ? Math.round(t / 24) + " hr" : t + " j"), L + f * w, H - 8); });
  list.forEach((p) => {
    g.strokeStyle = warnaPetak(p); g.fillStyle = warnaPetak(p); g.lineWidth = 2.5; g.lineJoin = "round";
    let pen = false;
    p.series[k].forEach((v, i) => {
      if (!has(v)) { pen = false; return; }
      if (pen) g.lineTo(X(i), Y(v)); else { g.beginPath(); g.moveTo(X(i), Y(v)); pen = true; }
      g.stroke(); g.beginPath(); g.moveTo(X(i), Y(v));
    });
    p.series[k].forEach((v, i) => { if (has(v)) { g.beginPath(); g.arc(X(i), Y(v), 2.5, 0, Math.PI * 2); g.fill(); } });
  });
}

function renderHeat() {
  const k = state.param, jam = state.data.hours;
  $("heat").innerHTML = aktif().map((p) => `<div class="rl" title="${esc(nama(p))}">${esc(nama(p))}</div>` + p.series[k].map((v, i, a) => {
    const t = Math.round(jam * (1 - i / (a.length - 1)));
    if (!has(v)) return `<div class="cell n" title="${esc(nama(p))}, ${t ? "-" + t + " j" : "kini"}: tidak ada data"></div>`;
    const l = levelOf(k, v);
    return `<div class="cell l${l}" title="${esc(nama(p))}, ${t ? "-" + t + " j" : "kini"}: ${fmt(k, v)} (${LEVEL[l]})"></div>`;
  }).join("")).join("");
}

function renderBanding() {
  const k = $("selParam").value || "moisture", vals = state.data.plots.map((p) => ({ n: nama(p), v: nilaiTerbaru(p, k) }));
  const mx = Math.max(1e-9, ...vals.filter((x) => has(x.v)).map((x) => Math.abs(x.v)));
  $("bars").innerHTML = vals.map((x) => `<div class="b"><span class="n" title="${esc(x.n)}">${esc(x.n)}</span><div class="t"><div class="f" style="width:${has(x.v) ? (Math.abs(x.v) / mx) * 100 : 0}%;background:${has(x.v) ? LC[levelOf(k, x.v)] : "#d9ddd0"}"></div></div><span class="v">${fmt(k, x.v)}</span></div>`).join("");
}

function renderDonut() {
  const cnt = [0, 0, 0];
  state.data.plots.forEach((p) => Object.keys(PARAM).forEach((k) => { const v = nilaiTerbaru(p, k); if (has(v)) cnt[levelOf(k, v)]++; }));
  const tot = cnt.reduce((a, b) => a + b, 0), C = 2 * Math.PI * 40; let off = 0;
  if (!tot) { $("donut").innerHTML = `<div class="empty">Belum ada pembacaan.</div>`; return; }
  const arcs = cnt.map((n, i) => { const len = (n / tot) * C, s = `<circle cx="60" cy="60" r="40" fill="none" stroke="${LC[i]}" stroke-width="18" stroke-dasharray="${len} ${C - len}" stroke-dashoffset="${-off}" transform="rotate(-90 60 60)"/>`; off += len; return s; }).join("");
  $("donut").innerHTML = `<svg viewBox="0 0 120 120" width="150" height="150" role="img" aria-label="Komposisi status pembacaan terbaru">${arcs}
    <text x="60" y="64" text-anchor="middle" font-size="20" font-weight="700" fill="#1f2a22">${tot}</text><text x="60" y="78" text-anchor="middle" font-size="9" fill="#5f6b60">pembacaan</text></svg>
    <ul>${cnt.map((n, i) => `<li><i style="background:${LC[i]}"></i>${LEVEL[i]}: <b>${n}</b></li>`).join("")}</ul>`;
}

function renderAlert() {
  const min = Number($("selLevel").value), nm = Object.fromEntries(state.data.plots.map((p) => [p.plot.plot_id, nama(p)]));
  const rows = state.data.alerts.filter((a) => ALERT_LEVEL[a.level] >= min && (state.petak === "all" || a.plot_id === state.petak));
  const isViewer = state.user && state.user.role === "Viewer";
  $("alertBody").innerHTML = rows.length ? rows.map((a, n) => {
    const key = kunciAlert(a), done = state.done.has(key), l = ALERT_LEVEL[a.level], pv = a.provenance;
    const actCell = isViewer
      ? `<span class="tag ln">Read-Only</span>`
      : `<button type="button" class="act" data-a="${esc(key)}">${done ? "Buka lagi" : "Tandai selesai"}</button>`;
    return `<tr class="${done ? "done" : ""}"><td><span class="num">${n + 1}</span></td><td>${esc(waktu(a.ts))}</td><td>${esc(nm[a.plot_id] || "petak tidak dikenal")}</td>
      <td title="${esc(pv.source + " v" + pv.version + " · " + pv.method)}">${esc(a.message)}</td><td>${tag("l" + l, ALERT_NAME[l])}</td>
      <td>${actCell}</td></tr>`;
  }).join("") : `<tr><td colspan="6" class="empty">Tidak ada peringatan pada pilihan ini.</td></tr>`;
}

/* ==================== RENDER PANEL ADMIN MODUL 2 ==================== */
function keepSelectOptions(selId, html) {
  const sel = $(selId);
  if (!sel) return;
  const prev = sel.value;
  sel.innerHTML = html;
  if (prev && Array.from(sel.options).some((o) => o.value === prev)) sel.value = prev;
}

function maxKnownTs(deviceId) {
  if (!state.m2) return 200;
  const dev = (state.m2.devices || []).find((d) => d.id === deviceId);
  let maxTs = dev && dev.last_timestamp_sec != null ? dev.last_timestamp_sec : 200;
  (state.m2.offline_buffer || []).forEach((b) => {
    if (b.raw && b.raw.device_id === deviceId && b.raw.timestamp_sec > maxTs) maxTs = b.raw.timestamp_sec;
  });
  return maxTs;
}

function syncSimMeta() {
  if (!state.m2) return;
  const devId = $("simDevice").value;
  const proto = $("simProto").value;
  const dev = (state.m2.devices || []).find((d) => d.id === devId);
  $("simToken").value = dev && dev.device_token ? dev.device_token : "-";
  $("simTarget").value = proto === "MQTT"
    ? `smart-soil/v1/${devId || "<device_id>"}/telemetry`
    : "POST /api/sensor/data";
  if (dev) {
    const safeTs = maxKnownTs(dev.id) + dev.sampling_interval_sec + 5;
    if (parseInt($("simTs").value, 10) <= maxKnownTs(dev.id)) $("simTs").value = safeTs;
  }
}

function renderAdminPanels() {
  if (!state.m2 || !state.user || state.user.role !== "Admin") return;
  const users = state.m2.users || [];
  const devs = state.m2.devices || [];
  const bufs = state.m2.offline_buffer || [];
  const reads = state.m2.m3_sink_records || [];

  keepSelectOptions(
    "regOwner",
    users.map((u) => `<option value="${esc(u.username)}">${esc(u.username)} (${esc(u.role)})</option>`).join("")
  );
  keepSelectOptions(
    "simDevice",
    devs.map((d) => `<option value="${esc(d.id)}">${esc(d.id)} (${esc(d.owner || "-")}, ${d.sampling_interval_sec}s)</option>`).join("")
  );

  // Tabel Pengguna & Peran
  $("userTableBody").innerHTML = users.map((u) => `
    <tr>
      <td><b>${esc(u.username)}</b></td>
      <td><span class="tag l0">${esc(u.role)}</span></td>
      <td>${u.perangkat && u.perangkat.length ? u.perangkat.map((x) => `<span class="m2-code">${esc(x)}</span>`).join(" ") : "-"}</td>
      <td>
        <div class="m2-dev-row">
          <select id="urole-${esc(u.username)}" style="max-width:130px;">
            <option value="Admin" ${u.role === "Admin" ? "selected" : ""}>Admin</option>
            <option value="Operator" ${u.role === "Operator" ? "selected" : ""}>Operator</option>
            <option value="Viewer" ${u.role === "Viewer" ? "selected" : ""}>Viewer</option>
          </select>
          <button type="button" class="ghost" data-save-role="${esc(u.username)}">Simpan</button>
          <button type="button" class="danger" data-del-user="${esc(u.username)}">Hapus</button>
        </div>
      </td>
    </tr>
  `).join("");

  // Status Gateway & Offline Buffer
  $("gwNetState").textContent = state.m2.network_online ? "ONLINE" : "OFFLINE";
  $("gwNetState").style.color = state.m2.network_online ? "#2f5d24" : "#991b1b";
  $("gwBufCount").textContent = bufs.length;
  const lastRec = reads[reads.length - 1];
  $("gwBuzzerState").textContent = lastRec && lastRec.buzzer_alarm_active ? "MENYALA (BAHAYA)" : "MATI (AMAN)";
  $("gwBuzzerState").style.color = lastRec && lastRec.buzzer_alarm_active ? "#991b1b" : "#2f5d24";

  $("gwBufBody").innerHTML = bufs.length
    ? bufs.map((b) => `
      <tr>
        <td><span class="m2-code">${esc(b.raw.event_id)}</span></td>
        <td><b>${esc(b.raw.device_id)}</b><br/><span class="note">t=${b.raw.timestamp_sec}s</span></td>
        <td>${esc(b.reason)}</td>
      </tr>
    `).join("")
    : `<tr><td colspan="3" class="empty">Antrean buffer kosong.</td></tr>`;

  if (lastRec) {
    $("gwM3Json").textContent = JSON.stringify({
      soil_reading: lastRec.reading,
      plot_meta: lastRec.plot_meta,
      anomalies: lastRec.anomalies,
      buzzer_alarm_active: lastRec.buzzer_alarm_active,
    }, null, 2);
  }
  syncSimMeta();
}

const renderFilter = () => { renderHero(); renderKpi(); renderGrafik(); renderHeat(); renderAlert(); };
function renderAll() {
  renderPilihan();
  renderPetak();
  renderFilter();
  renderBanding();
  renderDonut();
  renderAdminPanels();
}

/* ==================== MUAT DATA & AKSI BACKEND M2 ==================== */
async function muat(diam) {
  if (!state.token) return;
  if (!diam) $("kpi").textContent = "Memuat...";
  try {
    const { overview, m2 } = await ambilData(Number($("selRentang").value));
    state.data = overview;
    state.m2 = m2;
    state.user = m2.current_user;
    terapkanPeranUI();

    const j = overview.hours;
    $("periodTxt").textContent = j >= 48 ? Math.round(j / 24) + " hari terakhir" : j + " jam terakhir";
    $("updTxt").textContent = new Date(overview.generated_at).toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
    $("updTxt2").textContent = $("updTxt").textContent;

    if (!overview.plots.length) {
      tampilkanBanner("Belum ada petak/perangkat yang dipetakan untuk akun ini.", false);
      $("kpi").innerHTML = `<div class="empty">Belum ada data untuk ditampilkan.</div>`;
      ["hero", "petakList", "heat", "bars", "donut", "legend"].forEach((id) => ($(id).innerHTML = ""));
      $("alertBody").innerHTML = `<tr><td colspan="6" class="empty">Belum ada peringatan.</td></tr>`;
      const cv = $("chart"); cv.getContext("2d").clearRect(0, 0, cv.width, cv.height);
      renderAdminPanels();
      return;
    }
    tampilkanBanner("", false);
    renderAll();
  } catch (e) {
    tampilkanBanner(e.message + ". Periksa koneksi ke server lalu klik Muat ulang.", true);
    if (!state.data) $("kpi").innerHTML = `<div class="empty">Data belum bisa ditampilkan.</div>`;
  }
}

async function postJsonAuth(url, body, bannerId) {
  const r = await fetch(`${API_BASE}${url}`, {
    method: "POST",
    headers: authHeaders(),
    body: JSON.stringify(body),
  });
  const data = await r.json();
  setBannerBox(bannerId, `[HTTP ${r.status}] ${data.message}`, data.success ? "ok" : "err");
  await muat(true);
  return data.success;
}

async function setNetworkMode(online) {
  const r = await fetch(`${API_BASE}/api/network/mode`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-API-Key": GATEWAY_API_KEY },
    body: JSON.stringify({ online }),
  });
  const data = await r.json();
  setBannerBox("gwNetMsg", data.message, online ? "ok" : "");
  await muat(true);
}

function applyPreset(kind) {
  const devId = $("simDevice").value;
  const dev = ((state.m2 && state.m2.devices) || []).find((d) => d.id === devId);
  const interval = dev ? dev.sampling_interval_sec : 10;
  const baseTs = maxKnownTs(devId);

  if (kind === "fast") {
    const delta = Math.max(1, Math.floor(interval / 3));
    $("simTs").value = baseTs + delta;
    setBannerBox("gwSimMsg", `Timestamp diatur +${delta}s (< interval ${interval}s). Klik Kirim untuk menguji penolakan HTTP 429.`, "");
    return;
  }

  $("simTs").value = baseTs + interval + 5;
  if (kind === "normal") {
    $("simMoist").value = 67.5; $("simTemp").value = 28.2; $("simPh").value = 4.5; $("simEc").value = 1.2;
    setBannerBox("gwSimMsg", "Preset Normal (Good) dimuat. Klik Kirim Data Sensor.", "ok");
  } else if (kind === "suspect") {
    $("simMoist").value = 22.0; $("simTemp").value = 42.5; $("simPh").value = 2.8; $("simEc").value = 4.4;
    setBannerBox("gwSimMsg", "Preset Gambut Kering (Suspect) dimuat. Klik Kirim Data Sensor.", "");
  } else if (kind === "bad") {
    $("simMoist").value = 145.0; $("simTemp").value = 95.0; $("simPh").value = -2.0; $("simEc").value = 25.0;
    setBannerBox("gwSimMsg", "Preset Sensor Rusak (Bad + Alarm Buzzer 5V) dimuat. Klik Kirim Data Sensor.", "err");
  }
}

async function sendTelemetry() {
  const proto = $("simProto").value;
  const device_id = $("simDevice").value;
  const devToken = $("simToken").value;
  const raw = {
    event_id: `evt-${Date.now().toString().slice(-6)}-${state.evtSeq++}`,
    device_id,
    ts: new Date().toISOString(),
    timestamp_sec: parseInt($("simTs").value, 10),
    moisture_raw: parseFloat($("simMoist").value),
    temperature_raw: parseFloat($("simTemp").value),
    ph_raw: parseFloat($("simPh").value),
    ec_raw: parseFloat($("simEc").value),
  };

  const headers = { "Content-Type": "application/json", "X-API-Key": GATEWAY_API_KEY };
  if (devToken && devToken !== "-") headers["X-Device-Token"] = devToken;

  const url = proto === "MQTT" ? "/api/mqtt/publish" : "/api/sensor/data";
  const body = proto === "MQTT"
    ? { topic: `smart-soil/v1/${device_id}/telemetry`, payload: raw }
    : raw;

  const r = await fetch(`${API_BASE}${url}`, { method: "POST", headers, body: JSON.stringify(body) });
  const data = await r.json();
  const kind = r.status === 200 ? "ok" : r.status === 202 ? "" : "err";
  setBannerBox("gwSimMsg", `[HTTP ${r.status}] ${data.message}`, kind);
  await muat(true);
  if (r.status === 200 || r.status === 202) {
    const dev = ((state.m2 && state.m2.devices) || []).find((d) => d.id === device_id);
    const interval = dev ? dev.sampling_interval_sec : 10;
    $("simTs").value = maxKnownTs(device_id) + interval + 5;
  }
}

/* ==================== EVENT BINDINGS ==================== */
$("btnLogin").onclick = doLogin;
$("loginPass").addEventListener("keydown", (e) => { if (e.key === "Enter") doLogin(); });
$("btnLogout").onclick = doLogout;
$("btnLogoutMob").onclick = doLogout;

$("btnMuat").onclick = () => muat(false);
$("btnMuat2").onclick = () => muat(false);
$("selRentang").onchange = () => muat(false);
$("btnReset").onclick = () => { state.petak = "all"; state.param = "moisture"; $("selRentang").value = "24"; $("selLevel").value = "0"; $("selParam").value = "moisture"; muat(false); };
$("selPetak").onchange = (e) => { state.petak = e.target.value; renderFilter(); };
$("selLevel").onchange = () => state.data && renderAlert();
$("selParam").onchange = () => state.data && renderBanding();

$("simProto").onchange = syncSimMeta;
$("simDevice").onchange = syncSimMeta;
$("btnNetOff").onclick = () => setNetworkMode(false);
$("btnNetOn").onclick = () => setNetworkMode(true);
$("btnSendTel").onclick = sendTelemetry;

$("btnRegDevice").onclick = () => {
  postJsonAuth("/api/devices/register", {
    device_id: $("regDevId").value.trim(),
    nama: $("regDevName").value.trim(),
    tipe: "ESP32-DOIT + SIM7000E + ADS1115 + DS18B20 + DFRobot",
    initial_interval_sec: parseInt($("regInterval").value, 10),
    owner_username: $("regOwner").value,
    plot_meta: {
      plot_id: $("regPlotId").value.trim(),
      name: $("regPlotName").value.trim(),
      latitude: -2.2200,
      longitude: 113.9300,
      area_ha: parseFloat($("regArea").value),
      plant: $("regPlant").value.trim(),
    },
  }, "petakActionMsg");
};

$("btnAddUser").onclick = async () => {
  const ok = await postJsonAuth("/api/users/add", {
    username: $("newUsername").value.trim(),
    password: $("newPassword").value,
    role: $("newUserRole").value,
  }, "userActionMsg");
  if (ok) {
    $("newUsername").value = "";
    $("newPassword").value = "";
  }
};

document.addEventListener("click", (e) => {
  const q = e.target.closest("button[data-quick]");
  if (q) {
    const [u, p] = q.dataset.quick.split(":");
    $("loginUser").value = u;
    $("loginPass").value = p;
    doLogin();
    return;
  }

  const pr = e.target.closest("button[data-preset]");
  if (pr) { applyPreset(pr.dataset.preset); return; }

  const c = e.target.closest(".chips button");
  if (c && state.data) { state.param = c.dataset.p; renderChips(); renderGrafik(); renderHeat(); return; }

  const a = e.target.closest("button[data-a]");
  if (a && state.data) { const key = a.dataset.a; state.done.has(key) ? state.done.delete(key) : state.done.add(key); renderAlert(); renderHero(); return; }

  const si = e.target.closest("button[data-save-interval]");
  if (si) {
    const devId = si.dataset.saveInterval;
    const val = parseInt($(`intv-${devId}`).value, 10);
    postJsonAuth("/api/devices/interval", { device_id: devId, interval_sec: val }, "petakActionMsg");
    return;
  }

  const so = e.target.closest("button[data-save-owner]");
  if (so) {
    const devId = so.dataset.saveOwner;
    const newOwner = $(`own-${devId}`).value;
    postJsonAuth("/api/devices/owner", { device_id: devId, new_owner_username: newOwner }, "petakActionMsg");
    return;
  }

  const dd = e.target.closest("button[data-del-dev]");
  if (dd) {
    postJsonAuth("/api/devices/delete", { device_id: dd.dataset.delDev }, "petakActionMsg");
    return;
  }

  const sr = e.target.closest("button[data-save-role]");
  if (sr) {
    const uname = sr.dataset.saveRole;
    const newRole = $(`urole-${uname}`).value;
    postJsonAuth("/api/users/role", { username: uname, new_role: newRole }, "userActionMsg");
    return;
  }

  const du = e.target.closest("button[data-del-user]");
  if (du) {
    postJsonAuth("/api/users/delete", { username: du.dataset.delUser }, "userActionMsg");
    return;
  }
});

window.addEventListener("resize", () => state.data && state.data.plots.length && renderGrafik());

/* ==================== NAVIGASI SIDEBAR & MOBILE (UI LISA) ==================== */
const sheet = $("moreSheet"), backdrop = $("moreBackdrop"), btnMore = $("btnMore");

function bangunMenuMobile() {
  const extras = [...document.querySelectorAll("#nav a.extra")].filter((a) => !a.hidden);
  sheet.innerHTML = extras.map((a) => a.outerHTML.replace(/class="[^"]*"/, 'role="menuitem"')).join("");
}

function aturSheet(buka) {
  sheet.hidden = backdrop.hidden = !buka;
  btnMore.setAttribute("aria-expanded", String(buka));
}
btnMore.onclick = () => aturSheet(sheet.hidden);
backdrop.onclick = () => aturSheet(false);
sheet.addEventListener("click", (e) => { if (e.target.closest("a")) aturSheet(false); });
document.addEventListener("keydown", (e) => { if (e.key === "Escape") aturSheet(false); });
window.addEventListener("resize", () => aturSheet(false));

const links = [...document.querySelectorAll("#nav a")];
const io = new IntersectionObserver((es) => es.forEach((en) => {
  if (en.isIntersecting) {
    links.forEach((l) => l.classList.toggle("on", l.getAttribute("href") === "#" + en.target.id));
    btnMore.classList.toggle("on", links.some((l) => !l.hidden && l.classList.contains("extra") && l.classList.contains("on")));
  }
}), { rootMargin: "-30% 0px -60% 0px" });
document.querySelectorAll("section").forEach((s) => io.observe(s));

function aturSidebar(mini) {
  document.body.classList.toggle("mini", mini);
  const b = $("btnSide");
  b.setAttribute("aria-expanded", String(!mini));
  b.setAttribute("aria-label", mini ? "Lebarkan menu samping" : "Perkecil menu samping");
  b.title = mini ? "Lebarkan menu" : "Perkecil menu";
  if (state.data && state.data.plots.length) setTimeout(renderGrafik, 220);
}
let mini = false;
try { mini = localStorage.getItem("sidebarMini") === "1"; } catch (_) {}
aturSidebar(mini);
$("btnSide").onclick = () => {
  const m = !document.body.classList.contains("mini");
  aturSidebar(m);
  try { localStorage.setItem("sidebarMini", m ? "1" : "0"); } catch (_) {}
};

if (matchMedia("(min-width:901px)").matches) {
  const bts = document.querySelector(".bts");
  if (bts) bts.open = true;
}
bangunMenuMobile();
