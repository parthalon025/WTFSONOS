// A list of things that can be played or opened: favorites, playlists, stations, the library, history.
import { type ReactNode, useState } from 'react';

import { type Item, type PlayMode, useBackend } from '../contract';
import { KIND_NAMES, roomName } from '../format';
import { useApp, useLoad } from '../state';
import { Button, IconButton, Select } from './controls';
import { Art } from './playback';

/** What an alarm or a preset can be set to play: favorites, playlists and stations. */
export function useSavedMusic(): Item[] {
  const backend = useBackend();
  const saved = useLoad(
    'saved-music',
    async () => {
      const lists = await Promise.all([
        backend.call('list_favorites'),
        backend.call('list_playlists'),
        backend.call('list_radio_stations'),
      ]);
      return lists.flat().filter((item) => item.playable);
    },
    ['favorites', 'playlists', 'radio'],
  );
  return saved.data ?? [];
}

/** What can be done with one item, besides playing it now. */
function More({ item, children }: { item: Item; children?: ReactNode }) {
  const backend = useBackend();
  const { run, say, room } = useApp();
  const playlists = useLoad('playlists', () => backend.call('list_playlists'), ['playlists']);

  const enqueue = async (mode: PlayMode, done: string) => {
    if (room && (await run('play_item', { room: room.id, item: item.id, mode }))) say(done);
  };

  return (
    <div className="row">
      {item.playable && (
        <>
          <Button onClick={() => void enqueue('next', `${item.title} plays next.`)}>Play next</Button>
          <Button onClick={() => void enqueue('add', `${item.title} added to the queue.`)}>
            Add to queue
          </Button>
          <Button
            onClick={() =>
              void run('add_favorite', { item: item.id }).then((done) => {
                if (done) say(`${item.title} added to favorites.`);
              })
            }
          >
            Favorite
          </Button>
          {playlists.data && playlists.data.length > 0 && (
            <Select
              label={`Add ${item.title} to a playlist`}
              hideLabel
              value=""
              options={[
                ['', 'Add to playlist…'],
                ...playlists.data.map((list) => [list.id, list.title] as const),
              ]}
              onChange={(playlist) => {
                if (!playlist) return;
                void run('add_to_playlist', { playlist, item: item.id }).then((done) => {
                  if (done) say(`${item.title} added to the playlist.`);
                });
              }}
            />
          )}
        </>
      )}
      {children}
    </div>
  );
}

export function ItemRow({
  item,
  onOpen,
  extra,
  lead,
}: {
  item: Item;
  onOpen?: ((item: Item) => void) | undefined;
  /** More actions for this list, such as removing the item. */
  extra?: ReactNode;
  /** Shown before the art, such as a checkbox. */
  lead?: ReactNode;
}) {
  const { run, say, room, system } = useApp();
  const [open, setOpen] = useState(false);
  const detail = item.subtitle ?? KIND_NAMES[item.kind];
  const where = room && system ? roomName(system.rooms, room.id) : '';
  const titles = (
    <>
      <span className="title">{item.title}</span>
      <span className="sub">{detail}</span>
    </>
  );

  return (
    <li>
      <div className="item">
        {lead}
        <Art art={item.art} />
        {item.container && onOpen ? (
          <button
            type="button"
            className="titles"
            onClick={() => {
              onOpen(item);
            }}
          >
            {titles}
          </button>
        ) : (
          <span className="titles">{titles}</span>
        )}
        {item.playable && room && (
          <IconButton
            label={`Play ${item.title} in ${where}`}
            icon="play"
            onClick={() =>
              void run('play_item', { room: room.id, item: item.id, mode: 'replace' }).then((done) => {
                if (done) say(`Playing ${item.title} in ${where}.`);
              })
            }
          />
        )}
        {(item.playable || extra) && (
          <IconButton
            label={`More for ${item.title}`}
            icon="more"
            aria-expanded={open}
            onClick={() => {
              setOpen(!open);
            }}
          />
        )}
      </div>
      {open && (
        <div className="panel">
          <More item={item}>{extra}</More>
        </div>
      )}
    </li>
  );
}
