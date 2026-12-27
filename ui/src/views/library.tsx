// The household's own music library: browse, search, jump by letter and reindex.
import { useState } from 'react';

import { Button, IconButton, Select, TextField } from '../components/controls';
import { Confirm, Empty, Loaded } from '../components/feedback';
import { ItemRow } from '../components/ItemList';
import { type Item, type ItemPage, type LibraryCategory, type LibraryShare, useBackend } from '../contract';
import { useApp, useLoad } from '../state';

const PAGE = 100;

const CATEGORIES: readonly (readonly [LibraryCategory, string])[] = [
  ['artists', 'Artists'],
  ['albumArtists', 'Album artists'],
  ['albums', 'Albums'],
  ['tracks', 'Tracks'],
  ['genres', 'Genres'],
  ['composers', 'Composers'],
  ['playlists', 'Imported playlists'],
];

function Pages({ page, go }: { page: ItemPage; go: (offset: number) => void }) {
  if (page.total <= PAGE) return null;
  return (
    <div className="row">
      <span className="grow muted small mono">
        {page.offset + 1}–{page.offset + page.items.length} of {page.total}
      </span>
      <Button
        disabled={page.offset === 0}
        onClick={() => {
          go(Math.max(0, page.offset - PAGE));
        }}
      >
        Previous page
      </Button>
      <Button
        disabled={page.offset + page.items.length >= page.total}
        onClick={() => {
          go(page.offset + PAGE);
        }}
      >
        Next page
      </Button>
    </div>
  );
}

function Results({
  page,
  go,
  onOpen,
  label,
}: {
  page: ItemPage;
  go: (offset: number) => void;
  onOpen: (item: Item) => void;
  label: string;
}) {
  if (page.total === 0) return <Empty>Nothing found.</Empty>;
  return (
    <>
      <ul className="list" aria-label={label}>
        {page.items.map((item) => (
          <ItemRow key={item.id} item={item} onOpen={onOpen} />
        ))}
      </ul>
      <Pages page={page} go={go} />
    </>
  );
}

/** One folder of the library, with its letters. */
function Folder({ folder, onOpen }: { folder: Item | null; onOpen: (item: Item) => void }) {
  const backend = useBackend();
  const [offset, setOffset] = useState(0);
  const container = folder?.id ?? null;
  const key = `library/${container ?? ''}`;
  const page = useLoad(
    `${key}/${offset}`,
    () => backend.call('browse_library', { container, offset, limit: PAGE }),
    ['library'],
  );
  // Only long lists have letters worth jumping to.
  const long = (page.data?.total ?? 0) > PAGE;
  const letters = useLoad(`${key}/letters/${String(long)}`, () =>
    long && container ? backend.call('get_library_index', { container }) : Promise.resolve([]),
  );
  return (
    <>
      {letters.data && letters.data.length > 1 && (
        <nav className="row" aria-label="Jump to a letter">
          {letters.data.map((letter) => (
            <Button
              key={letter.label}
              tone="quiet"
              onClick={() => {
                setOffset(letter.offset);
              }}
            >
              {letter.label}
            </Button>
          ))}
        </nav>
      )}
      <Loaded {...page}>
        {(data) => <Results page={data} go={setOffset} onOpen={onOpen} label={folder?.title ?? 'Library'} />}
      </Loaded>
    </>
  );
}

function Search({
  category,
  query,
  onOpen,
}: {
  category: LibraryCategory;
  query: string;
  onOpen: (item: Item) => void;
}) {
  const backend = useBackend();
  const [offset, setOffset] = useState(0);
  const found = useLoad(`search/${category}/${query}/${offset}`, () =>
    backend.call('search_library', { category, query, offset, limit: PAGE }),
  );
  return (
    <Loaded {...found}>
      {(page) => <Results page={page} go={setOffset} onOpen={onOpen} label="Search results" />}
    </Loaded>
  );
}

function Shares() {
  const backend = useBackend();
  const { run, say } = useApp();
  const [removing, setRemoving] = useState<LibraryShare | null>(null);
  const status = useLoad('library/status', () => backend.call('get_library_status'), ['library']);
  return (
    <section className="section" aria-label="Library folders">
      <h3>Library folders</h3>
      <Loaded {...status}>
        {({ shares, indexing }) => (
          <>
            {indexing && <p role="status">Updating the library…</p>}
            {shares.length === 0 ? (
              <Empty>No shared folders are in your library.</Empty>
            ) : (
              <ul className="list">
                {shares.map((share) => (
                  <li key={share.id} className="item">
                    <span className="titles">
                      <span className="title mono small">{share.path}</span>
                    </span>
                    <IconButton
                      label={`Remove ${share.path}`}
                      icon="trash"
                      onClick={() => {
                        setRemoving(share);
                      }}
                    />
                  </li>
                ))}
              </ul>
            )}
            <div className="row">
              <Button
                icon="repeat"
                disabled={indexing}
                onClick={() =>
                  void run('reindex_library').then((done) => {
                    if (done) say('The library is updating.');
                  })
                }
              >
                Update library
              </Button>
              <Button onClick={() => void run('open_external_page', { page: 'sonosWebApp' })}>
                Add a folder in the Sonos web app
              </Button>
            </div>
          </>
        )}
      </Loaded>
      {removing && (
        <Confirm
          title="Remove this folder?"
          action="Remove"
          onClose={() => {
            setRemoving(null);
          }}
          onConfirm={() => void run('remove_library_share', { share: removing.id })}
        >
          <p>Its music leaves the library for every app. The files in {removing.path} are not touched.</p>
        </Confirm>
      )}
    </section>
  );
}

export function Library() {
  const backend = useBackend();
  const [path, setPath] = useState<Item[]>([]);
  const [category, setCategory] = useState<LibraryCategory>('artists');
  const [query, setQuery] = useState('');
  const [searched, setSearched] = useState<{ category: LibraryCategory; query: string } | null>(null);
  const history = useLoad(`searches/${searched?.query ?? ''}`, () => backend.call('list_recent_searches'), [
    'history',
  ]);
  const folder = path.at(-1) ?? null;

  const open = (item: Item) => {
    setSearched(null);
    setPath([...path, item]);
  };

  return (
    <div className="stack">
      <form
        className="row end"
        role="search"
        onSubmit={(event) => {
          event.preventDefault();
          if (query.trim()) setSearched({ category, query: query.trim() });
        }}
      >
        <Select label="Search in" value={category} options={CATEGORIES} onChange={setCategory} />
        <TextField label="Words" type="search" value={query} onChange={setQuery} />
        <Button type="submit">Search</Button>
      </form>
      {!searched && history.data && history.data.length > 0 && (
        <div className="row" aria-label="Recent searches" role="group">
          <span className="label">Recent</span>
          {history.data.slice(0, 5).map((words) => (
            <Button
              key={words}
              tone="quiet"
              onClick={() => {
                setQuery(words);
                setSearched({ category, query: words });
              }}
            >
              {words}
            </Button>
          ))}
        </div>
      )}
      <div className="row">
        {(searched !== null || path.length > 0) && (
          <IconButton
            label="Back"
            icon="left"
            onClick={() => {
              if (searched) setSearched(null);
              else setPath(path.slice(0, -1));
            }}
          />
        )}
        <h3 className="grow">
          {searched ? `Results for “${searched.query}”` : (folder?.title ?? 'Library')}
        </h3>
      </div>
      {searched ? (
        <Search key={`${searched.category}/${searched.query}`} {...searched} onOpen={open} />
      ) : (
        <Folder key={folder?.id ?? ''} folder={folder} onOpen={open} />
      )}
      <Shares />
    </div>
  );
}
