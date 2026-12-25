<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { heroStore } from "$lib/stores/hero.svelte";
  import {
    MODAL_TOP_BAR_ZONE_PX,
    modalStore,
    shouldHideModalTopBar,
  } from "$lib/stores/modal.svelte";
  import { m3Modal } from "$lib/utils/motion";
  import { trapTab } from "$lib/utils/focusA11y";
  import ArtistModalContent from "./ArtistModalContent.svelte";
  import ReleaseModalContent from "./ReleaseModalContent.svelte";
  import SettingsModalContent from "./SettingsModalContent.svelte";
  import TrackInfoModalContent from "./TrackInfoModalContent.svelte";

  const entry = $derived(modalStore.current);

  const entryKey = $derived.by(() => {
    if (!entry) return "";
    if (entry.type === "release") return `release:${entry.kind}:${entry.releaseId}`;
    if (entry.type === "artist") return `artist:${entry.artistId}`;
    if (entry.type === "trackInfo") return `trackInfo:${entry.trackId}`;
    if (entry.type === "settings") return "settings";
    return "";
  });

  const entryScrollKey = $derived.by(() => {
    if (!entry) return "";
    if (entry.type === "settings") return `${entryKey}:${entry.tab}`;
    if (entry.type === "artist") return `${entryKey}:${entry.tab}`;
    if (entry.type === "release") return `${entryKey}:${entry.tab ?? "tracks"}`;
    return entryKey;
  });

  function dialogIn(node: Element) {
    if (heroStore.isExpandActive()) {
      return fade(node, { duration: 220 });
    }
    return m3Modal(node, { duration: 260, startScale: 0.94, y: 14 });
  }

  function dialogOut(node: Element) {
    if (heroStore.activeFlight?.direction === "collapse") {
      return fade(node, { duration: 170 });
    }
    return m3Modal(node, { duration: 170, startScale: 0.96, y: 8 });
  }

  let dialogEl = $state<HTMLDivElement | null>(null);
  let topBarHidden = $state(false);

  // Focus trap: Tab не уводит фокус за пределы диалога (a11y).
  function handleKeydown(event: KeyboardEvent) {
    trapTab(event, dialogEl);
  }

  // При открытии модалки фокус переносится внутрь диалога.
  $effect(() => {
    if (entry && dialogEl) {
      dialogEl.focus();
    }
  });

  // Сбрасываем скрытие верхней панели при смене модального экрана или вкладки.
  $effect(() => {
    void entryScrollKey;
    topBarHidden = false;
  });

  // Скрываем плавающий крестик (и «Назад») при прокрутке контента,
  // заходящего под верхнюю панель (например, «Свойства файла» и «Настройки»).
  $effect(() => {
    const el = dialogEl;
    if (!el || !entry) return;
    const onScroll = (event: Event) => {
      const target = event.target;
      if (!(target instanceof HTMLElement)) return;
      const dialogTop = el.getBoundingClientRect().top;
      const scrollerTop = target.getBoundingClientRect().top;
      if (scrollerTop - dialogTop < MODAL_TOP_BAR_ZONE_PX) {
        topBarHidden = shouldHideModalTopBar(
          target.scrollTop,
          scrollerTop,
          dialogTop
        );
      }
    };
    el.addEventListener("scroll", onScroll, true);
    return () => el.removeEventListener("scroll", onScroll, true);
  });
</script>

{#if entry}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="modal-scrim fixed inset-0 z-40 flex items-center justify-center p-6"
    style="backdrop-filter: blur(3px);"
    in:fade={{ duration: 200 }}
    out:fade={{ duration: 160 }}
    onclick={() => modalStore.close()}
  >
    <div
      bind:this={dialogEl}
      class="modal-surface relative flex h-[min(78vh,680px)] w-[min(92vw,960px)] flex-col overflow-hidden rounded-[var(--md-sys-shape-dialog)] border shadow-2xl"
      in:dialogIn
      out:dialogOut
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
      role="dialog"
      aria-modal="true"
      tabindex="-1"
    >
      <!-- Top bar: Back (if stack > 1) and Close -->
      <div class="pointer-events-none absolute inset-x-0 top-0 z-10 flex items-center justify-between p-3">
        <div
          class="transition-all duration-150 {topBarHidden
            ? 'pointer-events-none -translate-y-2 opacity-0'
            : 'pointer-events-auto translate-y-0 opacity-100'}"
          aria-hidden={topBarHidden}
        >
          {#if modalStore.canGoBack}
            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] bg-transparent transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="color: var(--md-sys-color-on-surface);"
              onclick={() => modalStore.back()}
              tabindex={topBarHidden ? -1 : undefined}
              title="Назад"
              aria-label="Назад"
            >
              <Icon name="arrow_back" size={20} />
            </button>
          {/if}
        </div>

        <div
          class="transition-all duration-150 {topBarHidden
            ? 'pointer-events-none -translate-y-2 opacity-0'
            : 'pointer-events-auto translate-y-0 opacity-100'}"
          aria-hidden={topBarHidden}
        >
          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="background-color: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);"
            onclick={() => modalStore.close()}
            tabindex={topBarHidden ? -1 : undefined}
            title="Закрыть (Esc)"
            aria-label="Закрыть"
          >
            <Icon name="close" size={20} />
          </button>
        </div>
      </div>

      <!-- Swappable Content -->
      <div class="h-full w-full overflow-hidden">
        {#key entryKey}
          <div class="h-full w-full" in:fade={{ duration: 170 }}>
            {#if entry.type === "release"}
              <ReleaseModalContent
                releaseId={entry.releaseId}
                kind={entry.kind}
                activeTab={entry.tab ?? "tracks"}
              />
            {:else if entry.type === "artist"}
              <ArtistModalContent artistId={entry.artistId} activeTab={entry.tab} />
            {:else if entry.type === "trackInfo"}
              <TrackInfoModalContent trackId={entry.trackId} />
            {:else if entry.type === "settings"}
              <SettingsModalContent activeTab={entry.tab} />
            {/if}
          </div>
        {/key}
      </div>
    </div>
  </div>
{/if}

<style>
  .modal-scrim {
    background-color: color-mix(in srgb, var(--md-sys-color-scrim) 64%, transparent);
  }
  .modal-surface {
    background-color: var(--md-sys-color-surface-container);
    border-color: var(--md-sys-color-outline-variant);
  }
  :global([data-theme="oled"]) .modal-scrim {
    background-color: color-mix(in srgb, var(--md-sys-color-scrim) 78%, transparent);
  }
  :global([data-theme="oled"]) .modal-surface {
    border-color: rgba(255, 255, 255, 0.13);
  }
</style>
