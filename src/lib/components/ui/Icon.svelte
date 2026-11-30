<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";
  import {
    interpolatePlayPausePaths,
    prefersReducedMotion,
  } from "$lib/utils/motion";

  interface Props {
    name: string;
    filled?: boolean;
    size?: number;
    class?: string;
  }

  let { name, filled = false, size = 22, class: className = "" }: Props = $props();

  const isPlayPause = $derived(name === "play_arrow" || name === "pause");

  const morph = Tween.of(() => (name === "pause" ? 1 : 0), {
    duration: () => (prefersReducedMotion() ? 0 : 240),
    easing: cubicOut,
  });

  const morphPaths = $derived(interpolatePlayPausePaths(morph.current));

  let prevName: string | null = null;
  let prevFilled: boolean | null = null;
  let swapTick = $state(0);
  let popTick = $state(0);

  $effect(() => {
    const currentName = name;
    const currentFilled = filled;

    if (prevName !== null && prevName !== currentName && !isPlayPause) {
      swapTick += 1;
    }
    if (prevFilled !== null && !prevFilled && currentFilled) {
      popTick += 1;
    }

    prevName = currentName;
    prevFilled = currentFilled;
  });
</script>

{#if isPlayPause}
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    class="icon-play-morph select-none shrink-0 {className}"
    aria-hidden="true"
  >
    <path
      d={morphPaths.left}
      fill="currentColor"
      stroke="currentColor"
      stroke-width="1.35"
      stroke-linejoin="round"
      stroke-linecap="round"
    />
    <path
      d={morphPaths.right}
      fill="currentColor"
      stroke="currentColor"
      stroke-width="1.35"
      stroke-linejoin="round"
      stroke-linecap="round"
    />
  </svg>
{:else}
  {#key `${swapTick}-${popTick}`}
    <span
      data-icon={name}
      class="material-symbol select-none {className}"
      class:filled
      class:icon-swap={swapTick > 0}
      class:icon-pop={popTick > 0}
      style:font-size="{size}px"
      aria-hidden="true"
    >
      {name}
    </span>
  {/key}
{/if}
