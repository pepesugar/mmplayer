import { api } from "$lib/api/client";
import {
  INITIAL_ALBUMS,
  INITIAL_ARTISTS,
  INITIAL_FOLDERS,
  INITIAL_MIXES,
  INITIAL_PLAYLISTS,
  INITIAL_TRACKS,
} from "$lib/api/mockData";
import type {
  Album,
  Artist,
  LibrarySection,
  LibraryViewMode,
  MediaFolder,
  Mix,
  Playlist,
  ReleaseKind,
  ReleaseView,
  SortDirection,
  Track,
  TrackSortField,
} from "$lib/types";

export class LibraryStore {
  tracks = $state<Track[]>([...INITIAL_TRACKS]);
  albums = $state<Album[]>([...INITIAL_ALBUMS]);
  artists = $state<Artist[]>([...INITIAL_ARTISTS]);
  mixes = $state<Mix[]>([...INITIAL_MIXES]);
  playlists = $state<Playlist[]>([...INITIAL_PLAYLISTS]);
  folders = $state<MediaFolder[]>([...INITIAL_FOLDERS]);

  activeSection = $state<LibrarySection>("home");
  sidebarExpanded = $state<boolean>(false);
  searchQuery = $state<string>("");

  tracksViewMode = $state<LibraryViewMode>("list");
  albumsViewMode = $state<LibraryViewMode>("grid");
  artistsViewMode = $state<LibraryViewMode>("grid");

  trackSortField = $state<TrackSortField>("default");
  trackSortDir = $state<SortDirection>("asc");

  recentAlbums = $derived<Album[]>(
    [...this.albums]
      .sort((a, b) => b.addedAt.localeCompare(a.addedAt))
      .slice(0, 7)
  );

  visiblePlaylists = $derived<Playlist[]>(this.playlists.slice(0, 7));

  filteredTracks = $derived<Track[]>(this.computeFilteredTracks());
  filteredAlbums = $derived<Album[]>(this.computeFilteredAlbums());
  filteredArtists = $derived<Artist[]>(this.computeFilteredArtists());

  private computeFilteredTracks(): Track[] {
    const q = this.searchQuery.trim().toLowerCase();
    let list = q
      ? this.tracks.filter(
          (t) =>
            t.title.toLowerCase().includes(q) ||
            t.artistName.toLowerCase().includes(q) ||
            t.albumTitle.toLowerCase().includes(q) ||
            t.genre.toLowerCase().includes(q)
        )
      : [...this.tracks];

    if (this.trackSortField !== "default") {
      const dir = this.trackSortDir === "asc" ? 1 : -1;
      const field = this.trackSortField;
      list.sort((a, b) => {
        if (field === "year") {
          return ((a.year ?? 0) - (b.year ?? 0)) * dir;
        }
        if (field === "durationMs") {
          return (a.durationMs - b.durationMs) * dir;
        }
        return a[field].localeCompare(b[field], "ru") * dir;
      });
    }
    return list;
  }

  private computeFilteredAlbums(): Album[] {
    const q = this.searchQuery.trim().toLowerCase();
    if (!q) return this.albums;
    return this.albums.filter(
      (a) =>
        a.title.toLowerCase().includes(q) ||
        a.artistName.toLowerCase().includes(q) ||
        String(a.year ?? "").includes(q)
    );
  }

  private computeFilteredArtists(): Artist[] {
    const q = this.searchQuery.trim().toLowerCase();
    if (!q) return this.artists;
    return this.artists.filter((a) => a.name.toLowerCase().includes(q));
  }

  setSection(section: LibrarySection): void {
    this.activeSection = section;
  }

  toggleSidebar(): void {
    this.sidebarExpanded = !this.sidebarExpanded;
  }

  toggleTrackSort(field: TrackSortField): void {
    if (this.trackSortField === field) {
      this.trackSortDir = this.trackSortDir === "asc" ? "desc" : "asc";
    } else {
      this.trackSortField = field;
      this.trackSortDir = "asc";
    }
  }

  getTrackById(id: number): Track | undefined {
    return this.tracks.find((t) => t.id === id);
  }

  getTracksByIds(ids: number[]): Track[] {
    const map = new Map(this.tracks.map((t) => [t.id, t]));
    return ids.map((id) => map.get(id)).filter((t): t is Track => Boolean(t));
  }

  getAlbumTracks(albumId: number): Track[] {
    return this.tracks
      .filter((t) => t.albumId === albumId)
      .sort((a, b) => a.discNumber - b.discNumber || a.trackNumber - b.trackNumber);
  }

  getArtistById(artistId: number): Artist | undefined {
    return this.artists.find((a) => a.id === artistId);
  }

  getArtistTracks(artistId: number): Track[] {
    return this.tracks.filter((t) => t.artistId === artistId);
  }

  getArtistAlbums(artistId: number): Album[] {
    return this.albums
      .filter((a) => a.artistId === artistId)
      .sort((a, b) => (b.year ?? 0) - (a.year ?? 0));
  }

  getReleaseView(releaseId: string, kind: ReleaseKind): ReleaseView | null {
    if (kind === "album") {
      const album = this.albums.find((a) => String(a.id) === releaseId);
      if (!album) return null;
      return {
        id: String(album.id),
        kind: "album",
        title: album.title,
        subtitle: album.artistName,
        artistId: album.artistId,
        year: album.year,
        coverUrl: album.coverUrl,
        accentColor: album.accentColor,
        isFavorite: album.isFavorite,
        tracks: this.getAlbumTracks(album.id),
      };
    }

    if (kind === "mix") {
      const mix = this.mixes.find((m) => m.id === releaseId);
      if (!mix) return null;
      return {
        id: mix.id,
        kind: "mix",
        title: mix.title,
        subtitle: mix.subtitle,
        artistId: null,
        year: null,
        coverUrl: mix.coverUrl,
        accentColor: mix.accentColor,
        isFavorite: mix.isFavorite,
        tracks: this.getTracksByIds(mix.trackIds),
      };
    }

    const playlist = this.playlists.find((p) => p.id === releaseId);
    if (!playlist) return null;
    return {
      id: playlist.id,
      kind: "playlist",
      title: playlist.name,
      subtitle: playlist.subtitle,
      artistId: null,
      year: null,
      coverUrl: playlist.coverUrl,
      accentColor: playlist.accentColor,
      isFavorite: playlist.isFavorite,
      tracks: this.getTracksByIds(playlist.trackIds),
    };
  }

  toggleTrackFavorite(trackId: number): void {
    this.tracks = this.tracks.map((t) =>
      t.id === trackId ? { ...t, isFavorite: !t.isFavorite } : t
    );
  }

  toggleReleaseFavorite(releaseId: string, kind: ReleaseKind): void {
    if (kind === "album") {
      this.albums = this.albums.map((a) =>
        String(a.id) === releaseId ? { ...a, isFavorite: !a.isFavorite } : a
      );
    } else if (kind === "mix") {
      this.mixes = this.mixes.map((m) =>
        m.id === releaseId ? { ...m, isFavorite: !m.isFavorite } : m
      );
    } else {
      this.playlists = this.playlists.map((p) =>
        p.id === releaseId ? { ...p, isFavorite: !p.isFavorite } : p
      );
    }
  }

  addTrackToPlaylist(playlistId: string, trackId: number): boolean {
    let added = false;
    this.playlists = this.playlists.map((p) => {
      if (p.id !== playlistId) return p;
      if (p.trackIds.includes(trackId)) return p;
      added = true;
      return { ...p, trackIds: [...p.trackIds, trackId] };
    });
    return added;
  }

  createPlaylist(name: string, initialTrackId?: number): Playlist | null {
    const trimmed = name.trim();
    if (!trimmed) return null;
    const id = `pl-${Date.now()}`;
    const track = initialTrackId ? this.getTrackById(initialTrackId) : undefined;
    const created: Playlist = {
      id,
      name: trimmed,
      subtitle: "Локальный плейлист",
      coverUrl: track?.albumCoverUrl ?? null,
      accentColor: track?.albumAccentColor ?? "#8C7AE6",
      trackIds: initialTrackId ? [initialTrackId] : [],
      isFavorite: false,
      createdAt: new Date().toISOString(),
    };
    this.playlists = [created, ...this.playlists];
    return created;
  }

  async addFolder(): Promise<void> {
    const path = await api.pickFolderPath();
    if (!path) return;
    if (this.folders.some((f) => f.path.toLowerCase() === path.toLowerCase())) {
      return;
    }
    const nextId =
      this.folders.reduce((max, f) => Math.max(max, f.id), 0) + 1;
    const folder: MediaFolder = {
      id: nextId,
      path,
      recursive: true,
      trackCount: 0,
      lastScanAt: null,
      status: "scanning",
    };
    this.folders = [...this.folders, folder];
    await this.scanFolder(nextId);
  }

  async scanFolder(folderId: number): Promise<void> {
    this.folders = this.folders.map((f) =>
      f.id === folderId ? { ...f, status: "scanning" } : f
    );
    await api.scanFolder(folderId);
    setTimeout(() => {
      this.folders = this.folders.map((f) =>
        f.id === folderId
          ? {
              ...f,
              status: "idle",
              lastScanAt: new Date().toISOString(),
              trackCount: f.trackCount || 12,
            }
          : f
      );
    }, 600);
  }

  async reindexFolder(folderId: number): Promise<void> {
    this.folders = this.folders.map((f) =>
      f.id === folderId ? { ...f, status: "reindexing" } : f
    );
    await api.reindexFolder(folderId);
    setTimeout(() => {
      this.folders = this.folders.map((f) =>
        f.id === folderId
          ? { ...f, status: "idle", lastScanAt: new Date().toISOString() }
          : f
      );
    }, 900);
  }

  async removeFolder(folderId: number): Promise<void> {
    await api.removeFolder(folderId);
    this.folders = this.folders.filter((f) => f.id !== folderId);
  }
}

export const libraryStore = new LibraryStore();
