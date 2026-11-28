<script lang="ts">
	import { listTracks, searchTracks } from '../lib/api';
	import type { TrackItem } from '../lib/types';

	let query = $state('');
	let tracks = $state<TrackItem[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);

	async function loadTracks(searchQuery: string) {
		loading = true;
		error = null;
		try {
			tracks = searchQuery.trim() === '' ? await listTracks() : await searchTracks(searchQuery);
		} catch (err) {
			error = err instanceof Error ? err.message : 'Не удалось загрузить треки';
			tracks = [];
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		const q = query;
		const timeoutId = setTimeout(() => {
			loadTracks(q);
		}, 300);
		return () => {
			clearTimeout(timeoutId);
		};
	});

	function formatDuration(ms: number): string {
		const totalSeconds = Math.round(ms / 1000);
		const minutes = Math.floor(totalSeconds / 60);
		const seconds = totalSeconds % 60;
		return `${minutes}:${seconds.toString().padStart(2, '0')}`;
	}
</script>

<main class="library">
	<h1>Библиотека</h1>

	<input
		type="search"
		bind:value={query}
		placeholder="Поиск по библиотеке (FTS)"
		class="search"
	/>

	{#if loading}
		<p class="message">Загрузка…</p>
	{:else if error}
		<p class="message error">{error}</p>
	{:else if tracks.length === 0}
		<p class="message">Ничего не найдено</p>
	{:else}
		<table>
			<thead>
				<tr>
					<th>Название</th>
					<th>Исполнитель</th>
					<th>Альбом</th>
					<th>Формат</th>
					<th>Длительность</th>
				</tr>
			</thead>
			<tbody>
				{#each tracks as track (track.id)}
					<tr>
						<td>{track.title}</td>
						<td>{track.artistName}</td>
						<td>{track.albumTitle}</td>
						<td>{track.format}</td>
						<td>{formatDuration(track.durationMs)}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
</main>

<style>
	.library {
		padding: 1rem;
		font-family: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
	}

	.search {
		width: 100%;
		max-width: 32rem;
		padding: 0.5rem 0.75rem;
		margin-bottom: 1rem;
		border: 1px solid #ccc;
		border-radius: 0.375rem;
		font-size: 1rem;
	}

	table {
		width: 100%;
		border-collapse: collapse;
	}

	th,
	td {
		padding: 0.5rem 0.75rem;
		border-bottom: 1px solid #e5e5e5;
		text-align: left;
	}

	th {
		font-weight: 600;
		background-color: #f5f5f5;
	}

	.message {
		margin-top: 1rem;
		color: #666;
	}

	.error {
		color: #d32f2f;
	}
</style>
