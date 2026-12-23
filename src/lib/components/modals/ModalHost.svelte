<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { m3Modal } from "$lib/utils/motion";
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

  // Focus trap: Tab не уводит фокус за пределы диалога (a11y).
  function handleKeydown(event: KeyboardEvent) {
    if (event.key !== "Tab") return;
    const dialog = dialogEl;
    if (!dialog) return;
    const focusable = dialog.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
    );
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const active = document.activeElement as HTMLElement | null;
    if (event.shiftKey) {
      if (active === first || !dialog.contains(active)) {
        event.preventDefault();
        last.focus();
      }
    } else if (active === last) {
      event.preventDefault();
      first.focus();
    }
  }

  // При открытии модалки фокус переносится внутрь диалога.
  $effect(() => {
    if (entry && dialogEl) {
      dialogEl.focus();
    }
  });
</script>

{#if entry}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-40 flex items-center justify-center p-6"
    style="background-color: color-mix(in srgb, var(--md-sys-color-scrim) 64%, transparent); backdrop-filter: blur(3px);"
    in:fade={{ duration: 200 }}
    out:fade={{ duration: 160 }}
    onclick={() => modalStore.close()}
  >
    <div
      bind:this={dialogEl}
      class="relative flex h-[min(78vh,680px)] w-[min(92vw,960px)] flex-col overflow-hidden rounded-[var(--md-sys-shape-dialog)] border shadow-2xl"
      style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
      in:dialogIn
      out:dialogOut
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
      role="dialog"
      aria-modal="true"
      tabindex="-1"
    >
      <!-- Top bar: Back (if stack > 1) and Close -->
      <div class="pointer-events-none absolute inset-x-0 top-0 z-10 flex items-center justify-between p-4">
        <div class="pointer-events-auto">
          {#if modalStore.canGoBack}
            <button
              type="button"
              class="flex h-12 w-12 items-center justify-center rounded-full transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="background-color: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);"
              onclick={() => modalStore.back()}
              title="Назад"
              aria-label="Назад"
            >
              <Icon name="arrow_back" size={20} />
            </button>
          {/if}
        </div>

        <div class="pointer-events-auto">
          <button
            type="button"
            class="flex h-12 w-12 items-center justify-center rounded-full transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="background-color: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);"
            onclick={() => modalStore.close()}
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
