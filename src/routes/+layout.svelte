<script lang="ts">
	import { page } from '$app/state';
	import type { Snippet } from 'svelte';

	let { children }: { children: Snippet } = $props();
</script>

<nav>
	<a href="/" aria-current={page.url.pathname === '/' ? 'page' : undefined}>Библиотека</a>
	<a href="/settings" aria-current={page.url.pathname.startsWith('/settings') ? 'page' : undefined}>Настройки</a>
</nav>

{@render children()}

<style>
	nav {
		display: flex;
		gap: 1rem;
		padding: 0.5rem 1rem;
	}

	a {
		text-decoration: none;
	}

	a[aria-current='page'] {
		text-decoration: underline;
	}
</style>
