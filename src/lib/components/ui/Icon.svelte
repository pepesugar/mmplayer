<script lang="ts">
  interface Props {
    name: string;
    filled?: boolean;
    size?: number;
    class?: string;
  }

  let { name, filled = false, size = 22, class: className = "" }: Props = $props();
</script>

<span
  class="material-symbol select-none {className}"
  class:filled
  style:font-size="{size}px"
  aria-hidden="true"
>
  {name}
</span>
