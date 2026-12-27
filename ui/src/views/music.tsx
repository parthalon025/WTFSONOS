// Music: favorites, playlists, radio, the library, pasted links and what was played.
import { useState } from 'react';

import { Button, IconButton, TextField, useRowFocus } from '../components/controls';
import { Confirm, Empty, Loaded, Notice } from '../components/feedback';
import { ItemRow } from '../components/ItemList';
import { type Item, type PlayMode, type ShareLink, useBackend } from '../contract';
import { KIND_NAMES, roomName, SERVICE_NAMES } from '../format';
import { useApp, useLoad } from '../state';
import { Library } from './library';
import { Playlists } from './playlists';

function Favorites() {
  const backend = useBackend();
  const { run } = useApp();
  const favorites = useLoad('favorites', () => backend.call('list_favorites'), ['favorites']);
  // Gone from the list at once: the speakers go on listing a removed favorite for some seconds.
  const [removed, setRemoved] = useState<string[]>([]);
  const shown = favorites.data?.filter((item) => !removed.includes(item.id)) ?? null;
  const order = shown?.map((item) => item.id).join() ?? '';
  const remove = (id: string) => {
    setRemoved((old) => [...old, id]);
    void run('remove_favorite', { item: id }).then((done) => {
      if (done) return;
      setRemoved((old) => old.filter((each) => each !== id));
      favorites.reload();
    });
  };
  const { list, focusAfter } = useRowFocus<HTMLUListElement>(order);
  const reorder = (items: Item[], from: number, to: number) => {
    const ids = items.map((item) => item.id);
    ids.splice(to, 0, ...ids.splice(from, 1));
    focusAfter({ row: to, action: to < from ? 'up' : 'down' });
    void run('set_favorite_order', { items: ids });
  };
  return (
    <Loaded {...favorites} data={shown}>
      {(items) =>
        items.length === 0 ? (
          <Empty>
            No favorites yet. Use More on a playlist or an Apple Music song, then Add to favorites.
          </Empty>
        ) : (
          <ul className="list" aria-label="Favorites" ref={list}>
            {items.map((item, index) => (
              <ItemRow
                key={item.id}
                item={item}
                extra={
                  <>
                    <div className="pair">
                      <IconButton
                        label={`Move ${item.title} up`}
                        icon="up"
                        data-action="up"
                        disabled={index === 0}
                        onClick={() => {
                          reorder(items, index, index - 1);
                        }}
                      />
                      <IconButton
                        label={`Move ${item.title} down`}
                        icon="down"
                        data-action="down"
                        disabled={index === items.length - 1}
                        onClick={() => {
                          reorder(items, index, index + 1);
                        }}
                      />
                    </div>
                    <Button
                      onClick={() => {
                        focusAfter({ row: index, action: 'more' });
                        remove(item.id);
                      }}
                    >
                      Remove from favorites
                    </Button>
                  </>
                }
              />
            ))}
          </ul>
        )
      }
    </Loaded>
  );
}

function Radio() {
  const backend = useBackend();
  const { run, say } = useApp();
  const [title, setTitle] = useState('');
  const [url, setUrl] = useState('');
  const stations = useLoad('radio', () => backend.call('list_radio_stations'), ['radio']);
  return (
    <div className="stack">
      <Loaded {...stations}>
        {(items) =>
          items.length === 0 ? (
            <Empty>No saved stations yet.</Empty>
          ) : (
            <ul className="list" aria-label="Radio stations">
              {items.map((item) => (
                <ItemRow
                  key={item.id}
                  item={item}
                  extra={
                    <Button onClick={() => void run('remove_radio_station', { item: item.id })}>
                      Remove station
                    </Button>
                  }
                />
              ))}
            </ul>
          )
        }
      </Loaded>
      <form
        className="section"
        aria-label="Add a station"
        onSubmit={(event) => {
          event.preventDefault();
          void run('add_radio_station', { title: title.trim(), url: url.trim() }).then((done) => {
            if (!done) return;
            say(`Added ${title.trim()}.`);
            setTitle('');
            setUrl('');
          });
        }}
      >
        <h3>Add a station</h3>
        <TextField label="Name" value={title} onChange={setTitle} maxLength={60} />
        <TextField label="Stream address" type="url" value={url} onChange={setUrl} placeholder="https://" />
        <div className="row end">
          <Button type="submit">Add station</Button>
        </div>
      </form>
    </div>
  );
}

/** Paste a link from a music service and play it. */
function PasteLink() {
  const { run, room, system, say } = useApp();
  const [url, setUrl] = useState('');
  const [link, setLink] = useState<(ShareLink & { url: string }) | null>(null);
  const where = room && system ? roomName(system.rooms, room.id) : '';

  const play = async (mode: PlayMode, done: string) => {
    if (room && link && (await run('play_share_link', { room: room.id, url: link.url, mode }))) say(done);
  };

  return (
    <form
      className="stack"
      onSubmit={(event) => {
        event.preventDefault();
        const pasted = url.trim();
        setLink(null);
        void run('inspect_share_link', { url: pasted }).then((done) => {
          if (done) setLink({ ...done.value, url: pasted });
        });
      }}
    >
      <p className="muted">
        Copy a link in Spotify, Apple Music, TIDAL or Deezer and paste it here. The service must already be
        added in the Sonos app.
      </p>
      <TextField
        label="Link"
        type="url"
        value={url}
        onChange={(value) => {
          setUrl(value);
          setLink(null);
        }}
        placeholder="https://"
      />
      <div className="row end">
        <Button type="submit">Check link</Button>
      </div>
      {link &&
        (link.offered ? (
          <div className="card" role="group" aria-label="Link">
            <p>
              This is a {SERVICE_NAMES[link.service]} {KIND_NAMES[link.kind].toLowerCase()}. It plays in{' '}
              {where} if {SERVICE_NAMES[link.service]} is added in your Sonos app.
            </p>
            <div className="row">
              <Button tone="primary" icon="play" onClick={() => void play('replace', `Playing in ${where}.`)}>
                Play now
              </Button>
              <Button onClick={() => void play('next', 'It plays next.')}>Play next</Button>
              <Button onClick={() => void play('add', 'Added to the queue.')}>Add to queue</Button>
            </div>
          </div>
        ) : (
          <Notice
            report={{
              kind: 'serviceNotLinked',
              message: `${SERVICE_NAMES[link.service]} is not linked to your Sonos system.`,
              nextStep: 'Add the service in the Sonos app, then try again.',
            }}
          />
        ))}
    </form>
  );
}

function when(playedAt: number): string {
  return new Date(playedAt * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

function Recent() {
  const backend = useBackend();
  const { run } = useApp();
  const [asking, setAsking] = useState(false);
  const played = useLoad('history', () => backend.call('list_recently_played'), ['history']);
  return (
    <div className="stack">
      <Loaded {...played}>
        {(entries) =>
          entries.length === 0 ? (
            <Empty>Nothing played yet.</Empty>
          ) : (
            <ul className="list" aria-label="Recently played">
              {entries.map((entry) => (
                <ItemRow
                  key={`${entry.item.id}/${entry.playedAt}`}
                  item={{
                    ...entry.item,
                    subtitle: [entry.item.subtitle, when(entry.playedAt)].filter(Boolean).join(' · '),
                  }}
                />
              ))}
            </ul>
          )
        }
      </Loaded>
      <p className="muted small">This list is kept only on this PC.</p>
      <div className="row">
        <Button
          onClick={() => {
            setAsking(true);
          }}
        >
          Clear history
        </Button>
      </div>
      {asking && (
        <Confirm
          title="Clear history?"
          action="Clear"
          onClose={() => {
            setAsking(false);
          }}
          onConfirm={() => void run('clear_history')}
        >
          <p>Recently played items and past searches are removed from this PC.</p>
        </Confirm>
      )}
    </div>
  );
}

const TABS = {
  favorites: ['Favorites', Favorites],
  playlists: ['Playlists', Playlists],
  radio: ['Radio', Radio],
  library: ['Library', Library],
  link: ['Paste a link', PasteLink],
  recent: ['Recent', Recent],
} as const;

export function Music() {
  const { room, system } = useApp();
  const [tab, setTab] = useState<keyof typeof TABS>('favorites');
  const Current = TABS[tab][1];
  return (
    <div className="page">
      <div>
        <h2>Music</h2>
        {room && system && <p className="muted small">Plays in {roomName(system.rooms, room.id)}</p>}
      </div>
      <nav className="tabs" aria-label="Music sources">
        {Object.entries(TABS).map(([id, [label]]) => (
          <button
            key={id}
            type="button"
            aria-current={id === tab ? 'page' : undefined}
            onClick={() => {
              setTab(id as keyof typeof TABS);
            }}
          >
            {label}
          </button>
        ))}
      </nav>
      <Current />
    </div>
  );
}
