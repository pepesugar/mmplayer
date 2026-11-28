<script lang="ts">
	import { open } from '@tauri-apps/plugin-dialog';
	import {
		listFolders,
		addFolder,
		removeFolder,
		scanFolder,
		libraryStats,
		onScanProgress
	} from '../../lib/api';
	import type { Folder, LibraryStats, ScanProgress } from '../../lib/types';

	let folders = $state<Folder[]>([]);
	let stats = $state<LibraryStats>(0);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let scanningIds = $state<Set<number>>(new Set());
	let progressByFolder = $state<Map<number, ScanProgress>>(new Map());

	async function loadData(showLoading = true) {
		if (showLoading) loading = true;
		error = null;
		try {
			const [foldersResult, statsResult] = await Promise.all([listFolders(), libraryStats()]);
			folders = foldersResult;
			stats = statsResult;
		} catch (err) {
			error = err instanceof Error ? err.message : 'Не удалось загрузить настройки';
		} finally {
			if (showLoading) loading = false;
		}
	}

	async function handleAddFolder() {
		error = null;
		try {
			const path = await open({ directory: true });
			if (!path) return;
			await addFolder(path);
			await loadData(false);
		} catch (err) {
			error = err instanceof Error ? err.message : 'Не удалось добавить папку';
		}
	}

	async function handleScan(folderId: number) {
		error = null;
		scanningIds.add(folderId);
		try {
			await scanFolder(folderId);
			await loadData(false);
		} catch (err) {
			error = err instanceof Error ? err.message : 'Ошибка сканирования';
		} finally {
			scanningIds.delete(folderId);
			progressByFolder.delete(folderId);
		}
	}

	async function handleRemove(folderId: number) {
		error = null;
		try {
			await removeFolder(folderId);
			progressByFolder.delete(folderId);
			await loadData(false);
		} catch (err) {
			error = err instanceof Error ? err.message : 'Не удалось удалить папку';
		}
	}

	$effect(() => {
		loadData(true);
	});

	$effect(() => {
		const unlistenPromise = onScanProgress((p) => {
			progressByFolder.set(p.folderId, p);
		});
		return () => {
			unlistenPromise.then((unlisten) => unlisten());
		};
	});
</script>

<main class="settings">
	<h1>Настройки</h1>

	<section class="actions">
		<button type="button" onclick={handleAddFolder} disabled={loading}>Добавить папку</button>
	</section>

	<section class="stats">
		<p>Треков в библиотеке: <strong>{stats}</strong></p>
	</section>

	{#if loading && folders.length === 0}
		<p class="message">Загрузка…</p>
	{:else if error}
		<p class="message error">{error}</p>
	{/if}

	{#if folders.length > 0}
		<table>
			<thead>
				<tr>
					<th>Папка</th>
					<th>Последнее сканирование</th>
					<th>Прогресс</th>
					<th>Действия</th>
				</tr>
			</thead>
			<tbody>
				{#each folders as folder (folder.id)}
					<tr>
						<td class="path">{folder.path}</td>
						<td>{folder.lastScanAt ?? '—'}</td>
						<td>
							{#if scanningIds.has(folder.id)}
								{progressByFolder.get(folder.id)?.processed ?? 0}/{progressByFolder.get(
									folder.id
								)?.total ?? 0}
							{:else}
								—
							{/if}
						</td>
						<td class="actions-cell">
							<button
								type="button"
								onclick={() => handleScan(folder.id)}
								disabled={scanningIds.has(folder.id)}
							>
								Сканировать
							</button>
							<button
								type="button"
								onclick={() => handleRemove(folder.id)}
								disabled={scanningIds.has(folder.id)}
							>
								Удалить
							</button>
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{:else if !loading}
		<p class="message">Папки не добавлены</p>
	{/if}
</main>

<style>
	.settings {
		padding: 1rem;
		font-family: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
	}

	.actions {
		margin-bottom: 1rem;
	}

	.stats {
		margin-bottom: 1rem;
	}

	button {
		padding: 0.4rem 0.75rem;
		margin-right: 0.5rem;
		border: 1px solid #ccc;
		border-radius: 0.375rem;
		background-color: #fff;
		cursor: pointer;
	}

	button:disabled {
		opacity: 0.6;
		cursor: not-allowed;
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
		vertical-align: top;
	}

	th {
		font-weight: 600;
		background-color: #f5f5f5;
	}

	.path {
		word-break: break-all;
	}

	.actions-cell {
		white-space: nowrap;
	}

	.message {
		margin-top: 1rem;
		color: #666;
	}

	.error {
		color: #d32f2f;
	}
</style>
