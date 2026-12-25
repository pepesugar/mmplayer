<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { coverFallback } from "$lib/utils/coverFallback";

  interface Props {
    coverUrl: string | null;
    coverUrls?: string[];
    alt: string;
    placeholderIcon?: string;
    placeholderSize?: number;
    hoverZoom?: boolean;
    loading?: "lazy" | "eager";
  }

  let {
    coverUrl,
    coverUrls,
    alt,
    placeholderIcon = "album",
    placeholderSize = 44,
    hoverZoom = false,
    loading = "lazy",
  }: Props = $props();

  const tiles = $derived((coverUrls ?? []).filter(Boolean).slice(0, 4));
  const decoding = $derived(loading === "eager" ? "sync" : "async");
  const zoomClass = $derived(
    hoverZoom ? "transition-transform duration-300 group-hover:scale-[1.04]" : ""
  );
</script>

{#if tiles.length >= 4}
  <div class="grid h-full w-full grid-cols-2 grid-rows-2 {zoomClass}">
    {#each tiles as url, i (`${url}:${i}`)}
      <img
        src={url}
        alt="{alt} {i + 1}"
        class="h-full w-full object-cover"
        {loading}
        {decoding}
        use:coverFallback={alt}
      />
    {/each}
  </div>
{:else if tiles.length === 3}
  <div class="grid h-full w-full grid-cols-2 grid-rows-2 {zoomClass}">
    <img
      src={tiles[0]}
      alt="{alt} 1"
      class="row-span-2 h-full w-full object-cover"
      {loading}
      {decoding}
      use:coverFallback={alt}
    />
    <img
      src={tiles[1]}
      alt="{alt} 2"
      class="h-full w-full object-cover"
      {loading}
      {decoding}
      use:coverFallback={alt}
    />
    <img
      src={tiles[2]}
      alt="{alt} 3"
      class="h-full w-full object-cover"
      {loading}
      {decoding}
      use:coverFallback={alt}
    />
  </div>
{:else if tiles.length === 2}
  <div class="grid h-full w-full grid-cols-2 {zoomClass}">
    {#each tiles as url, i (`${url}:${i}`)}
      <img
        src={url}
        alt="{alt} {i + 1}"
        class="h-full w-full object-cover"
        {loading}
        {decoding}
        use:coverFallback={alt}
      />
    {/each}
  </div>
{:else if tiles.length === 1}
  <img
    src={tiles[0]}
    {alt}
    class="h-full w-full object-cover {zoomClass}"
    {loading}
    {decoding}
    use:coverFallback={alt}
  />
{:else if coverUrl}
  <img
    src={coverUrl}
    {alt}
    class="h-full w-full object-cover {zoomClass}"
    {loading}
    {decoding}
    use:coverFallback={alt}
  />
{:else}
  <div
    class="flex h-full w-full items-center justify-center opacity-60"
    style="color: var(--md-sys-color-on-surface-variant);"
  >
    <Icon name={placeholderIcon} size={placeholderSize} />
  </div>
{/if}
