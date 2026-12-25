<script lang="ts">
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import CoverArt from "$lib/components/ui/CoverArt.svelte";
  import Icon from "$lib/components/ui/Icon.svelte";
  import type { ArtistRef } from "$lib/types";
  import { heroStore } from "$lib/stores/hero.svelte";

  interface Props {
    title: string;
    subtitle?: string;
    coverUrl: string | null;
    coverUrls?: string[];
    circular?: boolean;
    placeholderIcon?: string;
    showShuffle?: boolean;
    heroKey?: string;
    onOpen: () => void;
    onPlay: () => void;
    onShuffle?: () => void;
    onSubtitleClick?: () => void;
    /** Артисты подзаголовка — каждый кликабелен отдельно. */
    subtitleArtists?: ArtistRef[];
    onSubtitleArtistClick?: (artist: ArtistRef) => void;
    onContextMenu?: (event: MouseEvent) => void;
  }

  let {
    title,
    subtitle = "",
    coverUrl,
    coverUrls,
    circular = false,
    placeholderIcon = "album",
    showShuffle = false,
    heroKey,
    onOpen,
    onPlay,
    onShuffle,
    onSubtitleClick,
    subtitleArtists,
    onSubtitleArtistClick,
    onContextMenu,
  }: Props = $props();

  let coverEl = $state<HTMLDivElement | null>(null);
  const coverHidden = $derived(heroStore.isCoverHidden(heroKey));

  function handleOpen() {
    if (heroKey && coverEl) {
      heroStore.captureSource(heroKey, coverEl, {
        coverUrl,
        coverUrls,
        placeholderIcon,
        circular,
        alt: title,
      });
    }
    onOpen();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="m3-card group flex cursor-pointer flex-col gap-3 rounded-[var(--md-sys-shape-fab)] border p-3 transition-all duration-200 hover:-translate-y-0.5 hover:shadow-lg"
  tabindex="0"
  role="button"
  aria-label={title}
  onclick={handleOpen}
  onkeydown={(e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      handleOpen();
    }
  }}
  oncontextmenu={onContextMenu}
>
  <div
    bind:this={coverEl}
    data-hero-source={heroKey}
    class="relative aspect-square w-full overflow-hidden border"
    class:rounded-full={circular}
    class:rounded-[var(--md-sys-shape-corner-extra-small)]={!circular}
    style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); visibility: {coverHidden ? 'hidden' : 'visible'};"
  >
    <CoverArt
      {coverUrl}
      {coverUrls}
      alt={title}
      {placeholderIcon}
      placeholderSize={44}
      hoverZoom
    />

    <div
      class="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/55 via-black/10 to-transparent opacity-0 transition-opacity duration-200 group-hover:opacity-100"
    ></div>

    <div
      class="absolute flex items-center gap-2 opacity-0 translate-y-2 transition-all duration-200 group-hover:opacity-100 group-hover:translate-y-0 {circular
        ? 'bottom-3 left-1/2 -translate-x-1/2'
        : 'bottom-2 left-2'}"
    >
      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] shadow-lg transition-transform hover:scale-105 active:scale-95"
        style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
        onclick={(e) => {
          e.stopPropagation();
          onPlay();
        }}
        title="Воспроизвести"
        aria-label="Воспроизвести {title}"
      >
        <Icon name="play_arrow" filled size={21} />
      </button>

      {#if showShuffle && onShuffle}
        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] shadow-lg transition-transform hover:scale-105 active:scale-95"
          style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
          onclick={(e) => {
            e.stopPropagation();
            onShuffle();
          }}
          title="Перемешать"
          aria-label="Перемешать {title}"
        >
          <Icon name="shuffle" size={18} />
        </button>
      {/if}
    </div>
  </div>

  <div class="min-w-0 px-1" class:text-center={circular}>
    <div
      class="truncate text-sm font-semibold leading-snug"
      style="color: var(--md-sys-color-on-surface);"
      {title}
    >
      {title}
    </div>
    {#if subtitle}
      {#if subtitleArtists && onSubtitleArtistClick}
        <div class="mt-0.5 max-w-full">
          <ArtistLinks
            artists={subtitleArtists}
            fallback={subtitle}
            onSelect={onSubtitleArtistClick}
          />
        </div>
      {:else if onSubtitleClick}
        <button
          type="button"
          class="mt-0.5 block max-w-full truncate text-xs transition-colors hover:underline"
          style="color: var(--md-sys-color-on-surface-variant);"
          onclick={(e) => {
            e.stopPropagation();
            onSubtitleClick();
          }}
        >
          {subtitle}
        </button>
      {:else}
        <div
          class="mt-0.5 truncate text-xs"
          style="color: var(--md-sys-color-on-surface-variant);"
          title={subtitle}
        >
          {subtitle}
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .m3-card {
    background-color: var(--md-sys-color-surface-container);
    border-color: var(--md-sys-color-outline-variant);
  }
  .m3-card:hover {
    background-color: var(--md-sys-color-surface-container-high);
  }

  /* OLED (TIDAL): карточки без «коробки» в покое — обложки на чистом #000000,
     при наведении/фокусе плавно проявляется графитовая подложка с тонкой рамкой. */
  :global([data-theme="oled"]) .m3-card {
    background-color: transparent;
    border-color: transparent;
  }
  :global([data-theme="oled"]) .m3-card:hover,
  :global([data-theme="oled"]) .m3-card:focus-visible {
    background-color: var(--md-sys-color-surface-container-high);
    border-color: var(--md-sys-color-outline-variant);
  }
</style>
