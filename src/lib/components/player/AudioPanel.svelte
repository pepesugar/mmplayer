<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { dspStore } from "$lib/stores/dsp.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { EQ_FREQUENCIES } from "$lib/types";
  import { m3Popover } from "$lib/utils/motion";

  const crossfadePct = $derived((dspStore.crossfadeSec / 12) * 100);

  function handleCrossfade(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    dspStore.setCrossfade(val);
  }

  function handleBand(index: number, event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    dspStore.setBand(index, val);
  }

  function handlePreampInput(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    if (!Number.isNaN(val)) {
      dspStore.setPreamp(val);
    }
  }
</script>

{#if playerStore.audioPanelOpen}
  <div
    class="fixed bottom-22 right-4 z-50 w-[min(94vw,430px)] origin-bottom-right rounded-[24px] border p-5 shadow-2xl"
    style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
    in:m3Popover={{ duration: 220, startScale: 0.93, y: 12 }}
    out:m3Popover={{ duration: 150, startScale: 0.95, y: 8 }}
    role="dialog"
    aria-label="Аудио панель"
    tabindex="-1"
  >
    <!-- Header -->
    <div class="mb-4 flex items-center justify-between gap-2">
      <div class="flex items-center gap-2.5">
        <h3 class="text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
          Аудио панель
        </h3>
        <button
          type="button"
          class="rounded-full px-2.5 py-0.5 text-[11px] font-medium transition-colors"
          style="background-color: {dspStore.bypass
            ? 'var(--md-sys-color-surface-container-highest)'
            : 'var(--md-sys-color-primary-container)'}; color: {dspStore.bypass
            ? 'var(--md-sys-color-on-surface-variant)'
            : 'var(--md-sys-color-on-primary-container)'};"
          onclick={() => dspStore.toggleBypass()}
          title="Переключить режим DSP (Bypass отключает все фильтры)"
        >
          {dspStore.bypass ? "Bypass" : "DSP Active"}
        </button>
      </div>

      <button
        type="button"
        class="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10"
        style="color: var(--md-sys-color-on-surface-variant);"
        onclick={() => playerStore.closeAudioPanel()}
        aria-label="Закрыть аудио панель"
      >
        <Icon name="close" size={19} />
      </button>
    </div>

    <!-- Crossfade -->
    <div class="mb-5">
      <div class="mb-2 flex items-center justify-between text-xs font-medium">
        <span style="color: var(--md-sys-color-on-surface);">Плавный переход</span>
        <span class="tabular-nums" style="color: var(--md-sys-color-primary);">
          {dspStore.crossfadeSec.toFixed(1)} сек
        </span>
      </div>
      <input
        type="range"
        min="0"
        max="12"
        step="0.5"
        value={dspStore.crossfadeSec}
        oninput={handleCrossfade}
        class="m3-slider w-full"
        style="--slider-pct: {crossfadePct}%;"
        aria-label="Плавный переход (секунды)"
      />
    </div>

    <!-- 10-band Equalizer -->
    <div class="mb-4">
      <div class="mb-2 flex items-center justify-between text-xs font-medium">
        <span style="color: var(--md-sys-color-on-surface);">Эквалайзер</span>
        <span class="tabular-nums text-[11px]" style="color: var(--md-sys-color-on-surface-variant);">
          ±12 дБ
        </span>
      </div>

      <div
        class="rounded-2xl border px-2.5 py-3"
        class:opacity-55={dspStore.bypass}
        style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
      >
        <!-- Row 1: dB readouts -->
        <div class="mb-1.5 grid grid-cols-10 gap-1">
          {#each EQ_FREQUENCIES as freq, idx (freq)}
            <span
              class="tabular-nums text-center text-[10px]"
              style="color: var(--md-sys-color-on-surface-variant);"
            >
              {dspStore.bands[idx] > 0 ? `+${dspStore.bands[idx].toFixed(0)}` : dspStore.bands[idx].toFixed(0)}
            </span>
          {/each}
        </div>

        <!-- Row 2: Vertical sliders with exact 0 dB center line -->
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
                class="m3-eq-slider"
                aria-label="Полоса {freq} Гц"
              />
            </div>
          {/each}
        </div>

        <!-- Row 3: Frequency labels -->
        <div class="mt-1.5 grid grid-cols-10 gap-1">
          {#each EQ_FREQUENCIES as freq (freq)}
            <span
              class="tabular-nums text-center text-[10px] font-medium"
              style="color: var(--md-sys-color-on-surface-variant);"
            >
              {freq}
            </span>
          {/each}
        </div>
      </div>
    </div>

    <!-- Bottom: Preamp + Reset -->
    <div class="flex items-center justify-between gap-3">
      <label class="flex items-center gap-2.5 text-xs font-medium">
        <span style="color: var(--md-sys-color-on-surface);">Пред. усиление</span>
        <div
          class="flex items-center rounded-xl border px-2 py-1"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
        >
          <input
            type="number"
            min="-12"
            max="12"
            step="0.5"
            value={dspStore.preampDb}
            onchange={handlePreampInput}
            class="tabular-nums w-12 bg-transparent text-center text-xs outline-none"
            style="color: var(--md-sys-color-on-surface);"
          />
          <span class="text-[11px] opacity-65">дБ</span>
        </div>
      </label>

      <button
        type="button"
        class="rounded-full border px-4 py-1.5 text-xs font-medium transition-colors hover:bg-white/10"
        style="border-color: var(--md-sys-color-outline); color: var(--md-sys-color-on-surface);"
        onclick={() => dspStore.reset()}
      >
        Reset
      </button>
    </div>
  </div>
{/if}
