<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { dspStore } from "$lib/stores/dsp.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import type { ReplayGainMode } from "$lib/types";
  import { m3Popover } from "$lib/utils/motion";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  const crossfadePct = $derived((dspStore.crossfadeSec / 12) * 100);

  const replayGainOptions: Array<{ value: ReplayGainMode; label: string }> = [
    { value: "off", label: "Выкл" },
    { value: "track", label: "RG трек" },
    { value: "album", label: "RG альбом" },
    { value: "manual", label: "Ручное" },
  ];

  // Ручное предусиление разблокировано только в режиме «Ручное».
  const preampLocked = $derived(dspStore.replayGainMode !== "manual");

  function handleCrossfade(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    dspStore.setCrossfade(val);
  }

  function openSoundSettings() {
    playerStore.closeAudioPanel();
    modalStore.openSettings("sound");
  }

  function handlePreampInput(event: Event) {
    const raw = (event.currentTarget as HTMLInputElement).value.trim();
    if (raw === "" || raw === "-" || raw === "+") return;
    const val = Number(raw);
    if (!Number.isNaN(val)) {
      dspStore.setPreamp(val);
    }
  }

  function handlePreampChange(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const raw = input.value.trim();
    const val = raw === "" ? 0 : Number(raw);
    if (Number.isNaN(val)) {
      input.value = String(dspStore.preampDb);
      return;
    }
    dspStore.setPreamp(val);
    input.value = String(dspStore.preampDb);
  }
</script>

{#if playerStore.audioPanelOpen}
  <div
    class="audio-popover fixed bottom-[120px] right-4 z-50 w-[min(94vw,430px)] origin-bottom-right rounded-[var(--md-sys-shape-dialog)] border px-5 pb-5 pt-3 shadow-2xl"
    in:m3Popover={{ duration: 220, startScale: 0.93, y: 12 }}
    out:m3Popover={{ duration: 150, startScale: 0.95, y: 8 }}
    role="dialog"
    aria-label="Аудио панель"
    tabindex="-1"
  >
    <!-- Header -->
    <div class="-mr-2 mb-4 flex items-center justify-between gap-2">
      <div class="flex items-center gap-2.5">
        <h3 class="text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
          Аудио панель
        </h3>
        <button
          type="button"
          class="inline-flex h-8 items-center rounded-[var(--md-sys-shape-chip)] px-3 text-[11px] font-medium transition-colors"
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
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] bg-transparent transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="color: var(--md-sys-color-on-surface);"
        onclick={() => playerStore.closeAudioPanel()}
        aria-label="Закрыть аудио панель"
      >
        <Icon name="close" size={20} />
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
        ondblclick={() => dspStore.setCrossfade(0)}
        class="m3-slider w-full"
        style="--slider-pct: {crossfadePct}%;"
        aria-label="Плавный переход (секунды)"
        title="Плавный переход между треками (двойной клик — выключить)"
      />
    </div>

    <!-- Предусиление: режим (Выкл / RG / Ручное) -->
    <div class="mb-5">
      <div class="mb-2 text-xs font-medium">
        <span style="color: var(--md-sys-color-on-surface);">Предусиление</span>
      </div>
      <div
        class="inline-flex items-center rounded-full border p-1"
        style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
        role="radiogroup"
        aria-label="Режим предусиления"
        use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
      >
        {#each replayGainOptions as option (option.value)}
          {@const selected = dspStore.replayGainMode === option.value}
          <button
            type="button"
            role="radio"
            aria-checked={selected}
            class="flex h-8 items-center gap-1 rounded-[var(--md-sys-shape-pill)] px-3 text-[11px] font-semibold transition-all duration-150"
            style="background-color: {selected
              ? 'var(--md-sys-color-secondary-container)'
              : 'transparent'}; color: {selected
              ? 'var(--md-sys-color-on-secondary-container)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => dspStore.setReplayGainMode(option.value)}
          >
            {#if selected}
              <Icon name="check" size={13} />
            {/if}
            <span>{option.label}</span>
          </button>
        {/each}
      </div>
    </div>

    <!-- Bottom: ручное предусиление + переход в настройки звука -->
    <div class="flex items-center justify-between gap-3">
      <div
        class="flex items-center gap-2.5 text-xs font-medium transition-opacity duration-150"
        class:opacity-45={preampLocked}
      >
        <button
          type="button"
          class="cursor-pointer bg-transparent p-0 text-left font-medium disabled:cursor-default"
          style="color: var(--md-sys-color-on-surface);"
          ondblclick={() => dspStore.setPreamp(0)}
          disabled={preampLocked}
          title="Двойной клик — сбросить в 0 дБ"
        >
          Пред. усиление
        </button>
        <div
          class="flex items-center gap-1 rounded-[var(--md-sys-shape-pill)] border p-1"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
        >
          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-pill)] text-sm leading-none transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-35"
            style="color: var(--md-sys-color-on-surface-variant);"
            onclick={() => dspStore.stepPreamp(-0.5)}
            disabled={preampLocked || dspStore.preampDb <= -12}
            aria-label="Уменьшить предусиление на 0.5 дБ"
          >
            −
          </button>
          <input
            type="number"
            min="-12"
            max="12"
            step="0.5"
            value={dspStore.preampDb}
            oninput={handlePreampInput}
            onchange={handlePreampChange}
            disabled={preampLocked}
            aria-label="Предварительное усиление (дБ)"
            class="tabular-nums w-11 bg-transparent text-center text-xs outline-none disabled:opacity-100"
            style="color: var(--md-sys-color-on-surface);"
          />
          <span class="text-[11px] opacity-65">дБ</span>
          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-pill)] text-sm leading-none transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-35"
            style="color: var(--md-sys-color-on-surface-variant);"
            onclick={() => dspStore.stepPreamp(0.5)}
            disabled={preampLocked || dspStore.preampDb >= 12}
            aria-label="Увеличить предусиление на 0.5 дБ"
          >
            +
          </button>
        </div>
      </div>

      <button
        type="button"
        class="inline-flex h-10 shrink-0 items-center rounded-[var(--md-sys-shape-corner-small)] border px-4 text-xs font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
        onclick={openSoundSettings}
        title="Эквалайзер, параметрические полосы и VST-плагины — в настройках звука"
      >
        Настройки звука
      </button>
    </div>
  </div>
{/if}

<style>
  .audio-popover {
    background-color: var(--md-sys-color-surface-container-high);
    border-color: var(--md-sys-color-outline-variant);
  }
  :global([data-theme="oled"]) .audio-popover {
    border-color: rgba(255, 255, 255, 0.13);
  }
</style>
