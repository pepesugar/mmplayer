<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";

  interface Props {
    title: string;
    subtitle?: string;
    coverUrl: string | null;
    circular?: boolean;
    placeholderIcon?: string;
    showShuffle?: boolean;
    onOpen: () => void;
    onPlay: () => void;
    onShuffle?: () => void;
    onSubtitleClick?: () => void;
  }

  let {
    title,
    subtitle = "",
    coverUrl,
    circular = false,
    placeholderIcon = "album",
    showShuffle = false,
    onOpen,
    onPlay,
    onShuffle,
    onSubtitleClick,
  }: Props = $props();
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="group flex cursor-pointer flex-col gap-2 rounded-2xl p-2 transition-colors hover:bg-[var(--md-sys-color-surface-container-high)]/60"
  onclick={onOpen}
>
  <div
    class="relative aspect-square w-full overflow-hidden border"
    class:rounded-full={circular}
    class:rounded-2xl={!circular}
    style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
  >
    {#if coverUrl}
      <img
        src={coverUrl}
        alt={title}
        class="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
        loading="lazy"
      />
    {:else}
      <div
        class="flex h-full w-full items-center justify-center"
        style="color: var(--md-sys-color-on-surface-variant);"
      >
        <Icon name={placeholderIcon} size={44} />
      </div>
    {/if}

    <div
      class="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/50 via-transparent to-transparent opacity-0 transition-opacity duration-200 group-hover:opacity-100"
    ></div>

    <div
      class="absolute flex items-center gap-1.5 opacity-0 translate-y-1 transition-all duration-200 group-hover:opacity-100 group-hover:translate-y-0 {circular
        ? 'bottom-3 left-1/2 -translate-x-1/2'
        : 'bottom-2.5 left-2.5'}"
    >
      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-full shadow-lg transition-transform hover:scale-105 active:scale-95"
        style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
        onclick={(e) => {
          e.stopPropagation();
          onPlay();
        }}
        title="Воспроизвести"
        aria-label="Воспроизвести {title}"
      >
        <Icon name="play_arrow" filled size={22} />
      </button>

      {#if showShuffle && onShuffle}
        <button
          type="button"
          class="flex h-9 w-9 items-center justify-center rounded-full shadow-lg transition-transform hover:scale-105 active:scale-95"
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

  <div class="min-w-0 px-0.5" class:text-center={circular}>
    <div
      class="truncate text-sm font-medium leading-snug"
      style="color: var(--md-sys-color-on-surface);"
      {title}
    >
      {title}
    </div>
    {#if subtitle}
      {#if onSubtitleClick}
        <button
          type="button"
          class="block max-w-full truncate text-xs transition-colors hover:underline"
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
          class="truncate text-xs"
          style="color: var(--md-sys-color-on-surface-variant);"
          title={subtitle}
        >
          {subtitle}
        </div>
      {/if}
    {/if}
  </div>
</div>
