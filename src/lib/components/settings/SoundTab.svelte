<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import ParametricEqCanvas from "$lib/components/settings/ParametricEqCanvas.svelte";
  import {
    dspStore,
    formatBandDb,
    normalizeParamBand,
    PARAM_BAND_LIMIT,
  } from "$lib/stores/dsp.svelte";
  import { vstStore, MAX_VST_PLUGINS } from "$lib/stores/vst.svelte";
  import { EQ_FREQUENCIES, type EqMode, type ParamBandType } from "$lib/types";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  // VST-менеджер лениво загружает список при первом открытии вкладки.
  let vstInitialized = $state(false);
  $effect(() => {
    if (vstInitialized || vstStore.loading) return;
    vstInitialized = true;
    void vstStore.init();
  });

  const eqModeOptions: Array<{ value: EqMode; label: string }> = [
    { value: "graphic", label: "Графический" },
    { value: "parametric", label: "Параметрический" },
  ];

  const paramTypeOptions: Array<{ value: ParamBandType; label: string }> = [
    { value: "peaking", label: "Колокольчик" },
    { value: "lowShelf", label: "Низкая полка" },
    { value: "highShelf", label: "Высокая полка" },
    { value: "lowCut", label: "Срез низов" },
    { value: "highCut", label: "Срез верхов" },
  ];

  function handleBand(index: number, event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    dspStore.setBand(index, val);
  }

  function handleParamFreq(index: number, event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const val = Number(input.value);
    if (Number.isNaN(val)) {
      input.value = String(dspStore.parametricBands[index]?.freqHz ?? 1000);
      return;
    }
    dspStore.updateParamBand(index, { freqHz: val });
    input.value = String(dspStore.parametricBands[index]?.freqHz ?? 1000);
  }

  function handleParamGain(index: number, event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    dspStore.updateParamBand(index, { gainDb: val });
  }

  function handleParamQ(index: number, event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    dspStore.updateParamBand(index, { q: val });
  }

  // Двухшаговое удаление VST-плагина (первый клик взводит, второй удаляет).
  let deleteVstArmedId = $state<number | null>(null);

  function onDeleteVstClick(id: number) {
    if (deleteVstArmedId !== id) {
      deleteVstArmedId = id;
      return;
    }
    deleteVstArmedId = null;
    void vstStore.remove(id);
  }

  function moveVst(index: number, delta: number) {
    const target = index + delta;
    if (target < 0 || target >= vstStore.plugins.length) return;
    deleteVstArmedId = null;
    void vstStore.reorder(index, target);
  }

  function handleVstParam(id: number, index: number, event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    vstStore.setParam(id, index, val);
  }
</script>

<h2 class="mb-5 text-[length:var(--md-sys-typescale-title-large)] font-semibold" style="color: var(--md-sys-color-on-surface);">
  Звук
</h2>

<!-- Режим эквалайзера -->
<div
  class="rounded-[var(--md-sys-shape-fab)] border p-5"
  style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
>
  <div class="mb-3 text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
    Тип эквалайзера
  </div>

  <div
    class="inline-flex items-center rounded-full border p-1"
    style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
    role="radiogroup"
    aria-label="Тип эквалайзера"
    use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
  >
    {#each eqModeOptions as option (option.value)}
      {@const selected = dspStore.eqMode === option.value}
      <button
        type="button"
        role="radio"
        aria-checked={selected}
        class="flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
        style="background-color: {selected
          ? 'var(--md-sys-color-secondary-container)'
          : 'transparent'}; color: {selected
          ? 'var(--md-sys-color-on-secondary-container)'
          : 'var(--md-sys-color-on-surface-variant)'};"
        onclick={() => dspStore.setEqMode(option.value)}
      >
        {#if selected}
          <Icon name="check" size={16} />
        {:else}
          <Icon name="check" size={16} class="invisible" />
        {/if}
        <span>{option.label}</span>
      </button>
    {/each}
  </div>

  <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
    {dspStore.eqMode === "graphic"
      ? "10 фиксированных полос: 31, 62, 125, 250, 500 Гц, 1, 2, 4, 8, 16 кГц."
      : "До 8 полос произвольного типа: колокольчик, полки и срезы."}
  </p>
</div>

<!-- Графический 10-полосный эквалайзер -->
{#if dspStore.eqMode === "graphic"}
  <div
    class="mt-4 rounded-[var(--md-sys-shape-fab)] border p-5"
    style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
  >
    <div class="mb-3 flex items-center justify-between text-sm font-medium">
      <span style="color: var(--md-sys-color-on-surface);">Эквалайзер</span>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        ±12 дБ
      </span>
    </div>

    <div
      class="border px-3 py-3"
      class:opacity-55={dspStore.bypass}
      style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
    >
      <div class="mb-1.5 grid grid-cols-10 gap-1">
        {#each EQ_FREQUENCIES as freq, idx (freq)}
          <span
            class="tabular-nums text-center text-[11px]"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            {formatBandDb(dspStore.bands[idx])}
          </span>
        {/each}
      </div>

      <div class="relative grid h-[150px] grid-cols-10 items-center gap-1">
        <div
          class="pointer-events-none absolute inset-x-0 top-1/2 h-px -translate-y-1/2 opacity-45"
          style="background-color: var(--md-sys-color-outline);"
        ></div>

        {#each EQ_FREQUENCIES as freq, idx (freq)}
          <div class="relative z-10 flex h-full items-center justify-center">
            <input
              type="range"
              min="-12"
              max="12"
              step="0.5"
              value={dspStore.bands[idx]}
              oninput={(e) => handleBand(idx, e)}
              ondblclick={() => dspStore.resetBand(idx)}
              class="m3-eq-slider"
              aria-label="Полоса {freq} Гц"
              title="Полоса {freq} Гц (двойной клик — сброс в 0 дБ)"
            />
          </div>
        {/each}
      </div>

      <div class="mt-1.5 grid grid-cols-10 gap-1">
        {#each EQ_FREQUENCIES as freq (freq)}
          <span
            class="tabular-nums text-center text-[11px] font-medium"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            {freq}
          </span>
        {/each}
      </div>
    </div>
  </div>
{/if}

<!-- Параметрический редактор -->
{#if dspStore.eqMode === "parametric"}
  <div
    class="mt-4 rounded-[var(--md-sys-shape-fab)] border p-5"
    style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
  >
    <div class="mb-3 flex items-center justify-between text-sm font-medium">
      <span style="color: var(--md-sys-color-on-surface);">Параметрические полосы</span>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {dspStore.parametricBands.length} / {PARAM_BAND_LIMIT}
      </span>
    </div>

    <div class="mb-3 flex flex-wrap gap-2">
      {#each paramTypeOptions as option (option.value)}
        <button
          type="button"
          class="inline-flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-chip)] px-3 text-xs font-medium transition-opacity hover:opacity-90 disabled:opacity-40"
          style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
          disabled={dspStore.parametricBands.length >= PARAM_BAND_LIMIT}
          onclick={() => dspStore.addParamBand(option.value)}
        >
          <Icon name="add" size={16} />
          <span>{option.label}</span>
        </button>
      {/each}
    </div>

    <!-- Визуальный канвас: кривая АЧХ, спектр, ручки полос -->
    <ParametricEqCanvas />

    {#if dspStore.parametricBands.length === 0}
      <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        Полосы не заданы — параметрический эквалайзер нейтрален.
      </p>
    {:else}
      <!-- Точное значение: слайдеры-карточки, сворачиваемый a11y-fallback -->
      <details class="mt-3 border" style="border-color: var(--md-sys-color-outline-variant);">
        <summary
          class="cursor-pointer select-none px-4 py-3 text-xs font-medium"
          style="color: var(--md-sys-color-on-surface);"
        >
          Точное значение
        </summary>
        <div class="space-y-3 p-3 pt-1">
        {#each dspStore.parametricBands as band, idx (idx)}
          <div
            class="border p-3"
            class:opacity-55={dspStore.bypass}
            style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
          >
            <div class="flex items-center gap-2">
              <span
                class="grid h-6 w-6 shrink-0 place-items-center rounded-full text-[11px] font-bold tabular-nums"
                style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
              >
                {idx + 1}
              </span>
              <select
                value={band.bandType}
                onchange={(e) =>
                  dspStore.updateParamBand(idx, {
                    bandType: (e.currentTarget as HTMLSelectElement).value as ParamBandType,
                  })}
                aria-label="Тип полосы {idx + 1}"
                class="h-8 rounded-[var(--md-sys-shape-text-field)] border px-2 text-xs font-medium outline-none"
                style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
              >
                {#each paramTypeOptions as option (option.value)}
                  <option value={option.value}>{option.label}</option>
                {/each}
              </select>

              <button
                type="button"
                class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] hover:bg-[var(--md-sys-color-error-container)] hover:text-[var(--md-sys-color-on-error-container)]"
                style="color: var(--md-sys-color-error);"
                aria-label="Удалить полосу {idx + 1}"
                onclick={() => dspStore.removeParamBand(idx)}
              >
                <Icon name="close" size={15} />
              </button>
            </div>

            <div class="mt-2.5 grid grid-cols-[110px_minmax(0,1fr)_72px] items-center gap-x-3 gap-y-2">
              <span class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                Частота, Гц
              </span>
              <input
                type="range"
                min="20"
                max="20000"
                step="5"
                value={band.freqHz}
                oninput={(e) => handleParamFreq(idx, e)}
                class="m3-slider w-full"
                aria-label="Частота полосы {idx + 1}"
              />
              <input
                type="number"
                min="20"
                max="20000"
                value={Math.round(band.freqHz)}
                onchange={(e) => handleParamFreq(idx, e)}
                aria-label="Частота полосы {idx + 1}, герцы"
                class="tabular-nums h-8 w-full rounded-[var(--md-sys-shape-text-field)] border bg-transparent px-2 text-center text-xs outline-none"
                style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
              />

              <span class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                Усиление
              </span>
              <input
                type="range"
                min="-12"
                max="12"
                step="0.5"
                value={band.gainDb}
                oninput={(e) => handleParamGain(idx, e)}
                ondblclick={() => dspStore.updateParamBand(idx, { gainDb: 0 })}
                class="m3-slider w-full"
                aria-label="Усиление полосы {idx + 1}"
                title="Двойной клик — сброс в 0 дБ"
              />
              <span class="tabular-nums text-center text-xs" style="color: var(--md-sys-color-primary);">
                {formatBandDb(band.gainDb)} дБ
              </span>

              <span class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                Q-фактор
              </span>
              <input
                type="range"
                min="0.1"
                max="8"
                step="0.05"
                value={band.q}
                oninput={(e) => handleParamQ(idx, e)}
                class="m3-slider w-full"
                aria-label="Q-фактор полосы {idx + 1}"
              />
              <span class="tabular-nums text-center text-xs" style="color: var(--md-sys-color-primary);">
                {band.q.toFixed(2)}
              </span>
            </div>
          </div>
        {/each}
        </div>
      </details>

      <button
        type="button"
        class="mt-3 h-10 rounded-[var(--md-sys-shape-button-small)] border px-4 text-xs font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="border-color: var(--md-sys-color-outline); color: var(--md-sys-color-on-surface);"
        onclick={() => dspStore.resetParametricBands()}
      >
        Убрать все полосы
      </button>
    {/if}
  </div>
{/if}

<!-- VST-плагины -->
<div
  class="mt-4 rounded-[var(--md-sys-shape-fab)] border p-5"
  style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
>
  <div class="mb-1 flex items-center justify-between text-sm font-medium">
    <span style="color: var(--md-sys-color-on-surface);">VST-плагины (VST2)</span>
    <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
      {vstStore.plugins.length} / {MAX_VST_PLUGINS}
    </span>
  </div>
  <p class="mb-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
    Поддерживаются VST2-библиотеки (.dll). Обработка идёт после встроенного DSP.
  </p>

  {#if vstStore.error}
    <div
      class="mb-3 rounded-[var(--md-sys-shape-snackbar)] px-4 py-2 text-xs font-medium"
      style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container);"
    >
      {vstStore.error}
    </div>
  {/if}

  <button
    type="button"
    class="inline-flex h-10 items-center gap-2 rounded-[var(--md-sys-shape-fab)] px-5 text-sm font-medium transition-transform hover:scale-[1.02] active:scale-95 disabled:opacity-40"
    style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
    disabled={vstStore.loading || vstStore.plugins.length >= MAX_VST_PLUGINS}
    onclick={() => void vstStore.addViaDialog()}
  >
    <Icon name="add" size={19} />
    <span>Добавить плагин</span>
  </button>

  {#if vstStore.plugins.length > 0}
    <div class="mt-3 space-y-3">
      {#each vstStore.plugins as plugin, idx (plugin.id)}
        <div
          class="border p-3"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
        >
          <div class="flex items-center gap-2">
            <Icon name="graphic_eq" size={20} class="shrink-0 text-[var(--md-sys-color-primary)]" />
            <div class="min-w-0 flex-1">
              <div class="truncate text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
                {plugin.name}
              </div>
              <div class="truncate text-[11px]" title={plugin.path} style="color: var(--md-sys-color-on-surface-variant);">
                {plugin.path}
              </div>
            </div>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-30"
              style="color: var(--md-sys-color-on-surface-variant);"
              disabled={idx === 0}
              aria-label="Выше в цепочке"
              onclick={() => moveVst(idx, -1)}
            >
              <Icon name="arrow_upward" size={16} />
            </button>
            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-30"
              style="color: var(--md-sys-color-on-surface-variant);"
              disabled={idx === vstStore.plugins.length - 1}
              aria-label="Ниже в цепочке"
              onclick={() => moveVst(idx, 1)}
            >
              <Icon name="arrow_downward" size={16} />
            </button>

            <button
              type="button"
              class="inline-flex h-8 items-center rounded-[var(--md-sys-shape-chip)] px-3 text-[11px] font-medium transition-colors"
              style="background-color: {plugin.enabled
                ? 'var(--md-sys-color-primary-container)'
                : 'var(--md-sys-color-surface-container-highest)'}; color: {plugin.enabled
                ? 'var(--md-sys-color-on-primary-container)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => void vstStore.setEnabled(plugin.id, !plugin.enabled)}
            >
              {plugin.enabled ? "Вкл" : "Выкл"}
            </button>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[var(--md-sys-color-error-container)] hover:text-[var(--md-sys-color-on-error-container)]"
              style="color: var(--md-sys-color-error);"
              title="Удаляет плагин из цепочки"
              onclick={() => onDeleteVstClick(plugin.id)}
            >
              <Icon name="close" size={15} />
            </button>
          </div>

          {#if deleteVstArmedId === plugin.id}
            <div class="mt-2 flex items-center gap-2">
              <span class="text-xs font-medium" style="color: var(--md-sys-color-error);">
                Удалить этот плагин?
              </span>
              <button
                type="button"
                class="h-8 rounded-[var(--md-sys-shape-chip)] px-3 text-[11px] font-medium"
                style="background-color: var(--md-sys-color-error); color: var(--md-sys-color-on-error);"
                onclick={() => onDeleteVstClick(plugin.id)}
              >
                Точно удалить
              </button>
              <button
                type="button"
                class="h-8 rounded-[var(--md-sys-shape-chip)] border px-3 text-[11px] font-medium"
                style="border-color: var(--md-sys-color-outline); color: var(--md-sys-color-on-surface);"
                onclick={() => (deleteVstArmedId = null)}
              >
                Отмена
              </button>
            </div>
          {/if}

          {#if plugin.params.length > 0}
            <div class="mt-2.5 grid grid-cols-[minmax(0,1fr)_56px] items-center gap-x-3 gap-y-1.5">
              {#each plugin.params as value, pIdx (pIdx)}
                <input
                  type="range"
                  min="0"
                  max="1"
                  step="0.01"
                  value={value}
                  oninput={(e) => handleVstParam(plugin.id, pIdx, e)}
                  class="m3-slider w-full"
                  aria-label="Параметр {pIdx + 1} плагина {plugin.name}"
                  title="Параметр {pIdx + 1}"
                />
                <span class="tabular-nums text-right text-[11px]" style="color: var(--md-sys-color-on-surface-variant);">
                  {value.toFixed(2)}
                </span>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
