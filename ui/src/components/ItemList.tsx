// A list of things that can be played or opened: favorites, playlists, stations, the library, history.
import { type ReactNode, useState } from 'react';

import { type Item, type PlayMode, useBackend } from '../contract';
import { KIND_NAMES, roomName } from '../format';
import { useApp, useLoad } from '../state';
import { Button, IconButton } from './controls';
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

/** Adding can take some seconds: the speakers list a new favorite late. */
export function useAddFavorite(): (item: Item) => void {
  const { run, say } = useApp();
  return (item) => {
    say(`Adding ${item.title} to favorites…`);
    void run('add_favorite', { item: item.id }).then((done) => {
      say(done ? `${item.title} added to favorites.` : '');
    });
  };
}

/** What can be done with one item, besides playing it now. */
function More({ item, children }: { item: Item; children?: ReactNode }) {
  const backend = useBackend();
  const { run, say, room } = useApp();
  const playlists = useLoad('playlists', () => backend.call('list_playlists'), ['playlists']);
  const [choosing, setChoosing] = useState(false);
  const addFavorite = useAddFavorite();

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
          {item.favoritable && (
            <Button
              onClick={() => {
                addFavorite(item);
              }}
            >
              Add to favorites
            </Button>
          )}
          {playlists.data && playlists.data.length > 0 && (
            // Not a select: the arrow keys change one at every press, and each would add the item.
            <Button
              aria-expanded={choosing}
              onClick={() => {
                setChoosing(!choosing);
              }}
            >
              Add to playlist
            </Button>
          )}
        </>
      )}
      {children}
      {choosing && (
        <ul className="row choices" aria-label={`Add ${item.title} to`}>
          {playlists.data?.map((playlist) => (
            <li key={playlist.id}>
              <Button
                onClick={() =>
                  void run('add_to_playlist', { playlist: playlist.id, item: item.id }).then((done) => {
                    if (done) say(`${item.title} added to ${playlist.title}.`);
                  })
                }
              >
                {playlist.title}
              </Button>
            </li>
          ))}
        </ul>
      )}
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
            data-action="play"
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
            data-action="more"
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
