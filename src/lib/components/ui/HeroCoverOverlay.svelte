<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { coverFallback } from "$lib/utils/coverFallback";
  import { heroStore, type ActiveHeroFlight } from "$lib/stores/hero.svelte";
  import {
    computeHeroDelta,
    computeScaledBorderRadius,
    formatClipPathInset,
    M3_EMPHASIZED,
  } from "$lib/utils/motion";

  function getFlightStyles(flight: ActiveHeroFlight) {
    const delta = computeHeroDelta(flight.fromRect, flight.toRect);
    const startRadius = computeScaledBorderRadius(
      flight.fromRadius,
      Math.min(delta.sx, delta.sy)
    );
    const startTransform = `translate3d(${delta.dx}px, ${delta.dy}px, 0) scale(${delta.sx}, ${delta.sy})`;
    const endTransform = "translate3d(0px, 0px, 0) scale(1, 1)";

    const startClip = formatClipPathInset(
      flight.fromClip,
      startRadius,
      delta.sx,
      delta.sy
    );
    const endClip = formatClipPathInset(flight.toClip, flight.toRadius, 1, 1);

    const startShadow =
      flight.direction === "expand"
        ? "0 8px 20px rgba(0, 0, 0, 0.28)"
        : "0 28px 72px rgba(0, 0, 0, 0.48), 0 8px 24px rgba(0, 0, 0, 0.3)";
    const endShadow =
      flight.direction === "expand"
        ? "0 28px 72px rgba(0, 0, 0, 0.48), 0 8px 24px rgba(0, 0, 0, 0.3)"
        : "0 4px 12px rgba(0, 0, 0, 0.2)";

    return {
      delta,
      startRadius,
      startTransform,
      endTransform,
      startClip,
      endClip,
      startShadow,
      endShadow,
    };
  }

  function flyCover(node: HTMLElement, flight: ActiveHeroFlight) {
    const styles = getFlightStyles(flight);
    if (!styles.delta.isValid) {
      heroStore.completeFlight(flight.id);
      return;
    }

    let finished = false;
    const done = () => {
      if (finished) return;
      finished = true;
      heroStore.completeFlight(flight.id);
    };

    const anim =
      typeof node.animate === "function"
        ? node.animate(
            [
              {
                transform: styles.startTransform,
                borderRadius: styles.startRadius,
                clipPath: styles.startClip,
                boxShadow: styles.startShadow,
              },
              {
                transform: styles.endTransform,
                borderRadius: flight.toRadius,
                clipPath: styles.endClip,
                boxShadow: styles.endShadow,
              },
            ],
            {
              duration: flight.durationMs,
              easing: M3_EMPHASIZED,
              fill: "forwards",
            }
          )
        : null;

    if (anim) {
      anim.onfinish = done;
      anim.oncancel = done;
    } else {
      done();
    }

    const safetyTimer = setTimeout(done, flight.durationMs + 120);

    return {
      destroy() {
        clearTimeout(safetyTimer);
        if (anim && anim.playState === "running") {
          anim.cancel();
        }
      },
    };
  }
</script>

{#if heroStore.activeFlight}
  {@const flight = heroStore.activeFlight}
  {@const initial = getFlightStyles(flight)}
  {#key flight.id}
    <div
      use:flyCover={flight}
      class="pointer-events-none fixed z-[60] origin-top-left overflow-hidden border will-change-transform"
      style="left: {flight.toRect.left}px; top: {flight.toRect.top}px; width: {flight.toRect.width}px; height: {flight.toRect.height}px; transform: {initial.startTransform}; border-radius: {initial.startRadius}; clip-path: {initial.startClip}; background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      aria-hidden="true"
    >
      {#if flight.meta.coverUrl}
        <img
          src={flight.meta.coverUrl}
          alt={flight.meta.alt ?? ""}
          class="h-full w-full object-cover"
          use:coverFallback={flight.meta.alt ?? "Обложка"}
        />
      {:else}
        <div
          class="flex h-full w-full items-center justify-center opacity-60"
          style="color: var(--md-sys-color-on-surface-variant);"
        >
          <Icon
            name={flight.meta.placeholderIcon ?? "album"}
            size={Math.round(Math.min(flight.toRect.width, flight.toRect.height) * 0.4)}
          />
        </div>
      {/if}
    </div>
  {/key}
{/if}
