<script lang="ts">
  import { themeStore } from "$lib/stores/theme.svelte";
  import { dspStore, normalizeParamBand, PARAM_BAND_LIMIT } from "$lib/stores/dsp.svelte";
  import { api } from "$lib/api/client";
  import {
    EQ_RESPONSE_SAMPLE_RATE,
    cascadeMagnitudeDb,
  } from "$lib/utils/eqResponse";
  import type { ParamBand } from "$lib/types";

  // --- Геометрия и оси -------------------------------------------------------

  const FREQ_MIN = 20;
  const FREQ_MAX = 20000;
  const LOG_RANGE = Math.log10(FREQ_MAX / FREQ_MIN); // 3 декады
  const CURVE_MIN_DB = -12;
  const CURVE_MAX_DB = 12;
  const SPECTRUM_MIN_DB = -60;
  const SPECTRUM_DB_RANGE = 60;
  const BINS = 256;
  const PAD_L = 34;
  const PAD_R = 10;
  const PAD_T = 10;
  const PAD_B = 22;
  const CURVE_POINTS = 240;

  const freqLabels: Array<{ f: number; text: string }> = [
    { f: 20, text: "20" },
    { f: 50, text: "50" },
    { f: 100, text: "100" },
    { f: 200, text: "200" },
    { f: 500, text: "500" },
    { f: 1000, text: "1k" },
    { f: 2000, text: "2k" },
    { f: 5000, text: "5k" },
    { f: 10000, text: "10k" },
    { f: 20000, text: "20k" },
  ];

  let canvas: HTMLCanvasElement | undefined = $state();
  let cssWidth = 0;
  let cssHeight = 0;

  // Спектр: цель из событий и сглаженное отображение (peak-decay).
  let targetBins = new Float32Array(BINS).fill(SPECTRUM_MIN_DB);
  let displayBins = new Float32Array(BINS).fill(SPECTRUM_MIN_DB);

  // Активное перетаскивание ручки (индекс полосы).
  let dragIndex: number | null = null;

  const bands = $derived(dspStore.parametricBands);

  // --- Цвета темы (кэш, пересчёт при смене темы) ------------------------------

  interface ThemeColors {
    primary: string;
    onPrimary: string;
    surfaceContainer: string;
    outlineVariant: string;
    onSurfaceVariant: string;
  }

  let colors: ThemeColors = {
    primary: "#6750a4",
    onPrimary: "#ffffff",
    surfaceContainer: "#211f26",
    outlineVariant: "#49454f",
    onSurfaceVariant: "#cac4d0",
  };

  function readColors(): ThemeColors {
    if (!canvas) return colors;
    const style = getComputedStyle(canvas);
    const pick = (name: string, fallback: string) =>
      style.getPropertyValue(name).trim() || fallback;
    return {
      primary: pick("--md-sys-color-primary", colors.primary),
      onPrimary: pick("--md-sys-color-on-primary", colors.onPrimary),
      surfaceContainer: pick(
        "--md-sys-color-surface-container",
        colors.surfaceContainer
      ),
      outlineVariant: pick(
        "--md-sys-color-outline-variant",
        colors.outlineVariant
      ),
      onSurfaceVariant: pick(
        "--md-sys-color-on-surface-variant",
        colors.onSurfaceVariant
      ),
    };
  }

  $effect(() => {
    // Читаем темы-зависимости: смена темы/палитры пересчитывает кэш цветов.
    void themeStore.mode;
    void themeStore.dynamicScope;
    void themeStore.seedHex;
    colors = readColors();
  });

  // --- Маппинг частота/дБ ↔ пиксели -------------------------------------------

  function plotWidth(): number {
    return Math.max(1, cssWidth - PAD_L - PAD_R);
  }

  function plotHeight(): number {
    return Math.max(1, cssHeight - PAD_T - PAD_B);
  }

  function xOfFreq(freq: number): number {
    const clamped = Math.min(FREQ_MAX, Math.max(FREQ_MIN, freq));
    return PAD_L + (Math.log10(clamped / FREQ_MIN) / LOG_RANGE) * plotWidth();
  }

  function freqOfX(x: number): number {
    const t = (x - PAD_L) / plotWidth();
    return FREQ_MIN * Math.pow(10, Math.min(1, Math.max(0, t)) * LOG_RANGE);
  }

  function yOfDb(db: number): number {
    const clamped = Math.min(CURVE_MAX_DB, Math.max(CURVE_MIN_DB, db));
    const zero = PAD_T + plotHeight() / 2;
    return zero - (clamped / CURVE_MAX_DB) * (plotHeight() / 2);
  }

  function dbOfY(y: number): number {
    const zero = PAD_T + plotHeight() / 2;
    return ((zero - y) / (plotHeight() / 2)) * CURVE_MAX_DB;
  }

  function yOfSpectrumDb(db: number): number {
    const zero = PAD_T + plotHeight() / 2;
    return zero - (db / SPECTRUM_DB_RANGE) * (plotHeight() / 2);
  }

  // --- Ручки полос -------------------------------------------------------------

  interface NodePoint {
    x: number;
    y: number;
    index: number;
  }

  function nodePoints(): NodePoint[] {
    return bands.map((band, index) => ({
      x: xOfFreq(band.freqHz),
      y: yOfDb(band.gainDb),
      index,
    }));
  }

  function nodeRadius(q: number): number {
    // Фидбек-минимум 6px: ручки заметнее на глаз, хит-зона прежняя (20px).
    return Math.min(11, Math.max(6, 12 - q));
  }

  function nearestNode(px: number, py: number, maxDist: number): number | null {
    let best: number | null = null;
    let bestDist = maxDist;
    for (const node of nodePoints()) {
      const dist = Math.hypot(node.x - px, node.y - py);
      if (dist <= bestDist) {
        bestDist = dist;
        best = node.index;
      }
    }
    return best;
  }

  function canvasPoint(event: PointerEvent | MouseEvent | WheelEvent): {
    x: number;
    y: number;
  } | null {
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  // --- Взаимодействие -----------------------------------------------------------

  function isCutType(band: ParamBand): boolean {
    return band.bandType === "lowCut" || band.bandType === "highCut";
  }

  function handlePointerDown(event: PointerEvent) {
    const point = canvasPoint(event);
    if (!point) return;
    const idx = nearestNode(point.x, point.y, 20);
    if (idx === null) return;
    dragIndex = idx;
    canvas?.setPointerCapture(event.pointerId);
    event.preventDefault();
  }

  function handlePointerMove(event: PointerEvent) {
    const point = canvasPoint(event);
    if (!point) return;
    if (dragIndex === null) {
      // Курсор-подсказка при наведении на ручку.
      const idx = nearestNode(point.x, point.y, 20);
      if (canvas) canvas.style.cursor = idx !== null ? "grab" : "default";
      return;
    }
    const band = bands[dragIndex];
    if (!band) return;
    const patch: Partial<ParamBand> = { freqHz: freqOfX(point.x) };
    if (!isCutType(band)) {
      patch.gainDb = dbOfY(point.y);
    }
    dspStore.updateParamBand(dragIndex, patch);
    if (canvas) canvas.style.cursor = "grabbing";
  }

  function handlePointerUp(event: PointerEvent) {
    if (dragIndex !== null) {
      canvas?.releasePointerCapture(event.pointerId);
      dragIndex = null;
    }
  }

  function handleDoubleClick(event: MouseEvent) {
    const point = canvasPoint(event);
    if (!point) return;
    const inside =
      point.x >= PAD_L &&
      point.x <= cssWidth - PAD_R &&
      point.y >= PAD_T &&
      point.y <= cssHeight - PAD_B;
    if (!inside) return;
    const idx = nearestNode(point.x, point.y, 20);
    if (idx !== null) {
      // Двойной клик по ручке — сброс усиления в 0 дБ.
      dspStore.updateParamBand(idx, { gainDb: 0 });
      return;
    }
    // Двойной клик по пустому месту — новая peaking-полоса в этой точке.
    if (bands.length >= PARAM_BAND_LIMIT) return;
    const fresh = normalizeParamBand({
      bandType: "peaking",
      freqHz: freqOfX(point.x),
      gainDb: dbOfY(point.y),
      q: 1,
    });
    dspStore.addParamBand("peaking");
    // addParamBand добавляет дефолтную полосу — заменяем её значения.
    const last = dspStore.parametricBands.length - 1;
    dspStore.updateParamBand(last, {
      freqHz: fresh.freqHz,
      gainDb: fresh.gainDb,
      q: fresh.q,
    });
  }

  // Клавиатурное управление (a11y-дубль pointer-жестов): выбранная полоса.
  let kbdIndex: number | null = null;

  function handleCanvasFocus() {
    kbdIndex = bands.length > 0 ? Math.min(kbdIndex ?? 0, bands.length - 1) : null;
  }

  function handleCanvasKeyDown(event: KeyboardEvent) {
    // Нет выбранной полосы: Enter добавляет новую peaking-полосу в центр.
    if (kbdIndex === null || kbdIndex >= bands.length) {
      kbdIndex = bands.length > 0 ? Math.min(kbdIndex ?? 0, bands.length - 1) : null;
      if (kbdIndex === null) {
        if (event.key === "Enter" && bands.length < PARAM_BAND_LIMIT) {
          const fresh = normalizeParamBand({ bandType: "peaking", freqHz: 1000, gainDb: 0, q: 1 });
          dspStore.addParamBand("peaking");
          const last = dspStore.parametricBands.length - 1;
          dspStore.updateParamBand(last, { freqHz: fresh.freqHz, gainDb: fresh.gainDb, q: fresh.q });
          kbdIndex = last;
        }
        return;
      }
    }
    const band = bands[kbdIndex];
    if (!band) return;
    switch (event.key) {
      case "ArrowLeft":
      case "ArrowRight": {
        const factor = event.key === "ArrowRight" ? 1.05 : 1 / 1.05;
        dspStore.updateParamBand(kbdIndex, {
          freqHz: Math.round(Math.min(20000, Math.max(20, band.freqHz * factor))),
        });
        event.preventDefault();
        break;
      }
      case "ArrowUp":
      case "ArrowDown": {
        if (event.shiftKey) {
          // Shift+стрелки — Q-фактор.
          const delta = event.key === "ArrowUp" ? 0.1 : -0.1;
          dspStore.updateParamBand(kbdIndex, {
            q: Math.min(8, Math.max(0.1, band.q + delta)),
          });
        } else {
          // Стрелки — усиление (для срезов не влияет на звук, но хранится).
          const delta = event.key === "ArrowUp" ? 0.5 : -0.5;
          dspStore.updateParamBand(kbdIndex, {
            gainDb: Math.min(12, Math.max(-12, band.gainDb + delta)),
          });
        }
        event.preventDefault();
        break;
      }
      case "Delete":
      case "Backspace": {
        dspStore.removeParamBand(kbdIndex);
        kbdIndex = bands.length > 0 ? Math.min(kbdIndex, bands.length - 1) : null;
        event.preventDefault();
        break;
      }
      case "Enter": {
        if (bands.length < PARAM_BAND_LIMIT) {
          dspStore.addParamBand("peaking");
          kbdIndex = dspStore.parametricBands.length - 1;
        }
        event.preventDefault();
        break;
      }
    }
  }

  function handleWheel(event: WheelEvent) {
    const point = canvasPoint(event);
    if (!point) return;
    const idx = nearestNode(point.x, point.y, 24);
    if (idx === null) return;
    const band = bands[idx];
    if (!band) return;
    const factor = event.deltaY < 0 ? 1.1 : 1 / 1.1;
    dspStore.updateParamBand(idx, { q: band.q * factor });
    event.preventDefault();
  }

  // Колесо нужно как non-passive (preventDefault), вешаем вручную.
  $effect(() => {
    const el = canvas;
    if (!el) return;
    el.addEventListener("wheel", handleWheel, { passive: false });
    return () => el.removeEventListener("wheel", handleWheel);
  });

  // --- Подписка на спектр (анализатор живёт, пока канвас смонтирован) ----------

  $effect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    api.onSpectrum((bins) => {
      if (disposed || bins.length === 0) return;
      const count = Math.min(BINS, bins.length);
      for (let i = 0; i < count; i++) {
        targetBins[i] = bins[i];
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    void api.setSpectrumEnabled(true);
    return () => {
      disposed = true;
      unlisten?.();
      void api.setSpectrumEnabled(false);
    };
  });

  // --- Отрисовка -----------------------------------------------------------------

  function resize(): void {
    if (!canvas) return;
    const parentWidth = canvas.clientWidth;
    const parentHeight = canvas.clientHeight;
    if (parentWidth === 0 || parentHeight === 0) return;
    const dpr = window.devicePixelRatio || 1;
    cssWidth = parentWidth;
    cssHeight = parentHeight;
    canvas.width = Math.round(parentWidth * dpr);
    canvas.height = Math.round(parentHeight * dpr);
    const ctx = canvas.getContext("2d");
    if (ctx) ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  $effect(() => {
    const el = canvas;
    if (!el) return;
    const observer = new ResizeObserver(() => resize());
    observer.observe(el);
    resize();
    return () => observer.disconnect();
  });

  // Рендер-цикл: только пока компонент смонтирован (лёгкий, без аллокаций).
  $effect(() => {
    let raf = 0;
    let stopped = false;
    const loop = () => {
      if (stopped) return;
      draw();
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => {
      stopped = true;
      cancelAnimationFrame(raf);
    };
  });

  function draw(): void {
    if (!canvas || cssWidth === 0) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    // Спектр: быстрый подъём к цели, медленное затухание.
    for (let i = 0; i < BINS; i++) {
      const target = targetBins[i];
      const current = displayBins[i];
      displayBins[i] = target > current ? target : current * 0.86;
    }

    ctx.clearRect(0, 0, cssWidth, cssHeight);
    const plotW = plotWidth();
    const plotH = plotHeight();

    // Фон.
    ctx.fillStyle = colors.surfaceContainer;
    ctx.beginPath();
    ctx.roundRect(PAD_L, PAD_T, plotW, plotH, 12);
    ctx.fill();
    ctx.save();
    ctx.beginPath();
    ctx.roundRect(PAD_L, PAD_T, plotW, plotH, 12);
    ctx.clip();

    // Сетка: вертикали октав/декад.
    ctx.lineWidth = 1;
    ctx.strokeStyle = colors.outlineVariant;
    ctx.globalAlpha = 0.35;
    ctx.beginPath();
    for (const { f } of freqLabels) {
      const x = Math.round(xOfFreq(f)) + 0.5;
      ctx.moveTo(x, PAD_T);
      ctx.lineTo(x, PAD_T + plotH);
    }
    ctx.stroke();
    // Горизонтали дБ.
    ctx.beginPath();
    for (const db of [-12, -6, 6, 12]) {
      const y = Math.round(yOfDb(db)) + 0.5;
      ctx.moveTo(PAD_L, y);
      ctx.lineTo(PAD_L + plotW, y);
    }
    ctx.stroke();
    // Нулевая линия — заметнее.
    ctx.globalAlpha = 0.6;
    const zeroY = Math.round(yOfDb(0)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(PAD_L, zeroY);
    ctx.lineTo(PAD_L + plotW, zeroY);
    ctx.stroke();
    ctx.globalAlpha = 1;

    // Спектр: заливка от нулевой линии вниз.
    ctx.globalAlpha = 0.18;
    ctx.fillStyle = colors.primary;
    ctx.beginPath();
    ctx.moveTo(PAD_L, yOfSpectrumDb(SPECTRUM_MIN_DB));
    for (let i = 0; i < BINS; i++) {
      const f = FREQ_MIN * Math.pow(10, (i / (BINS - 1)) * LOG_RANGE);
      ctx.lineTo(xOfFreq(f), yOfSpectrumDb(displayBins[i]));
    }
    ctx.lineTo(PAD_L + plotW, yOfSpectrumDb(SPECTRUM_MIN_DB));
    ctx.closePath();
    ctx.fill();
    // Верхняя кромка спектра — чуть ярче.
    ctx.globalAlpha = 0.4;
    ctx.strokeStyle = colors.primary;
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    for (let i = 0; i < BINS; i++) {
      const f = FREQ_MIN * Math.pow(10, (i / (BINS - 1)) * LOG_RANGE);
      const x = xOfFreq(f);
      const y = yOfSpectrumDb(displayBins[i]);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
    ctx.globalAlpha = 1;

    // Кривая АЧХ каскада полос.
    ctx.strokeStyle = colors.primary;
    ctx.lineWidth = 2;
    ctx.globalAlpha = dspStore.bypass ? 0.45 : 0.95;
    ctx.beginPath();
    for (let p = 0; p <= CURVE_POINTS; p++) {
      const f = FREQ_MIN * Math.pow(10, (p / CURVE_POINTS) * LOG_RANGE);
      const x = xOfFreq(f);
      const db = cascadeMagnitudeDb(bands, f, EQ_RESPONSE_SAMPLE_RATE);
      const y = yOfDb(db);
      if (p === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
    ctx.globalAlpha = 1;

    // Ручки полос: кружок (гейновые типы) или ромб (срезы); радиус ~ обратно Q.
    for (const node of nodePoints()) {
      const band = bands[node.index];
      if (!band) continue;
      const r = nodeRadius(band.q);
      const active = dragIndex === node.index;
      ctx.beginPath();
      if (isCutType(band)) {
        // Ромб для срезов.
        ctx.moveTo(node.x, node.y - r);
        ctx.lineTo(node.x + r, node.y);
        ctx.lineTo(node.x, node.y + r);
        ctx.lineTo(node.x - r, node.y);
        ctx.closePath();
      } else {
        ctx.arc(node.x, node.y, r, 0, Math.PI * 2);
      }
      ctx.fillStyle = colors.primary;
      ctx.globalAlpha = dspStore.bypass ? 0.5 : 1;
      ctx.fill();
      ctx.strokeStyle = colors.onPrimary;
      ctx.lineWidth = active ? 2 : 1;
      ctx.stroke();
      ctx.globalAlpha = 1;
    }

    ctx.restore();

    // Подписи: частоты снизу, дБ слева.
    ctx.font = "10px 'Segoe UI Variable', 'Segoe UI', Roboto, system-ui, sans-serif";
    ctx.fillStyle = colors.onSurfaceVariant;
    ctx.textAlign = "center";
    for (const { f, text } of freqLabels) {
      ctx.fillText(text, xOfFreq(f), cssHeight - 8);
    }
    ctx.textAlign = "right";
    for (const db of [-12, -6, 0, 6, 12]) {
      const label = db === 0 ? "0" : db > 0 ? `+${db}` : String(db);
      ctx.fillText(label, PAD_L - 4, yOfDb(db) + 3);
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<!-- Canvas доступен с клавиатуры через role="application" (SR API), клавиатурные дубли жестов ниже. -->
<div
  class="rounded-[var(--md-sys-shape-fab)] border p-2"
  style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
  tabindex="0"
  role="application"
  aria-label="Визуальный параметрический эквалайзер: кривая АЧХ, спектр и ручки полос"
  onfocus={handleCanvasFocus}
  onkeydown={handleCanvasKeyDown}
>
  <canvas
    bind:this={canvas}
    class="block h-[300px] w-full rounded-[var(--md-sys-shape-corner-small)]"
    style="touch-action: none;"
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={handlePointerUp}
    ondblclick={handleDoubleClick}
  ></canvas>
  <p class="px-2 pt-1 pb-1 text-[11px]" style="color: var(--md-sys-color-on-surface-variant);">
    Мышь: тяните ручки — вверх/вниз усиление, влево/вправо частота, колесо — Q.
    Двойной клик по ручке — сброс усиления, по полю — новая полоса.
    Клавиатура: Tab — фокус, стрелки — усиление/частота, Shift+стрелки — Q, Enter — новая полоса, Delete — удалить полосу.
  </p>
</div>
