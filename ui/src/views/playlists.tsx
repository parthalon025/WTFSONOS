// Sonos playlists: the list, and editing one.
import { useState } from 'react';

import { Button, IconButton, TextField, useRowFocus } from '../components/controls';
import { Confirm, Empty, Loaded } from '../components/feedback';
import { ItemRow } from '../components/ItemList';
import { type CommandName, type Commands, type Item, type ItemPage, useBackend } from '../contract';
import { rowKeys } from '../format';
import { useApp, useLoad } from '../state';

const PAGE = 100;

/** A name and one button, used to create and to rename. */
function NameForm({
  label,
  action,
  initial = '',
  onSave,
}: {
  label: string;
  action: string;
  initial?: string;
  onSave: (name: string) => Promise<boolean>;
}) {
  const [name, setName] = useState(initial);
  return (
    <form
      className="row end"
      onSubmit={(event) => {
        event.preventDefault();
        void onSave(name.trim()).then((saved) => {
          if (saved) setName(initial);
        });
      }}
    >
      <TextField label={label} value={name} onChange={setName} maxLength={60} />
      <Button type="submit">{action}</Button>
    </form>
  );
}

function Entries({ playlist, page, reload }: { playlist: Item; page: ItemPage; reload: () => void }) {
  const { run } = useApp();
  const { items, updateId, offset } = page;
  const { list, focusAfter } = useRowFocus<HTMLUListElement>(updateId);
  const keys = rowKeys(items);
  const edit = async <K extends CommandName>(
    command: K,
    args: Commands[K]['args'],
    focus: { index: number; action: string },
  ) => {
    focusAfter({ row: focus.index - offset, action: focus.action });
    const done = await run<CommandName>(command, args);
    if (done) return;
    focusAfter(null);
    reload();
  };
  return (
    <ul className="list" aria-label={`Tracks in ${playlist.title}`} ref={list}>
      {items.map((item, i) => {
        const index = offset + i;
        const move = (to: number, action: string) =>
          void edit(
            'move_in_playlist',
            { playlist: playlist.id, from: index, to, updateId },
            { index: to, action },
          );
        return (
          <ItemRow
            key={keys[i]}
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
                      move(index - 1, 'up');
                    }}
                  />
                  <IconButton
                    label={`Move ${item.title} down`}
                    icon="down"
                    data-action="down"
                    disabled={index === page.total - 1}
                    onClick={() => {
                      move(index + 1, 'down');
                    }}
                  />
                </div>
                <Button
                  data-action="remove"
                  onClick={() =>
                    void edit(
                      'remove_from_playlist',
                      { playlist: playlist.id, indexes: [index], updateId },
                      { index, action: 'remove' },
                    )
                  }
                >
                  Remove from playlist
                </Button>
              </>
            }
          />
        );
      })}
    </ul>
  );
}

function Playlist({ playlist, back }: { playlist: Item; back: () => void }) {
  const backend = useBackend();
  const { run, room, say } = useApp();
  const [limit, setLimit] = useState(PAGE);
  const [asking, setAsking] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [title, setTitle] = useState(playlist.title);
  const tracks = useLoad(
    `playlist/${playlist.id}`,
    () => backend.call('get_playlist', { playlist: playlist.id, offset: 0, limit }),
    ['playlists'],
  );
  const shown = { ...playlist, title };

  return (
    <div className="stack">
      <div className="row">
        <IconButton label="Back to playlists" icon="left" onClick={back} />
        <h3 className="grow">{title}</h3>
      </div>
      <div className="row">
        {room && (
          <Button
            tone="primary"
            icon="play"
            onClick={() =>
              void run('play_item', { room: room.id, item: playlist.id, mode: 'replace' }).then((done) => {
                if (done) say(`Playing ${title}.`);
              })
            }
          >
            Play all
          </Button>
        )}
        <Button
          aria-expanded={renaming}
          onClick={() => {
            setRenaming(!renaming);
          }}
        >
          Rename
        </Button>
        <Button
          onClick={() => {
            setAsking(true);
          }}
        >
          Delete
        </Button>
      </div>
      {renaming && (
        <NameForm
          label="New name"
          action="Save name"
          initial={title}
          onSave={async (name) => {
            const done = await run('rename_playlist', { playlist: playlist.id, title: name });
            if (done) {
              setTitle(name);
              setRenaming(false);
            }
            return done !== null;
          }}
        />
      )}
      <Loaded {...tracks}>
        {(page) =>
          page.total === 0 ? (
            <Empty>This playlist is empty. Add music with “Add to playlist” on any track.</Empty>
          ) : (
            <>
              <Entries playlist={shown} page={page} reload={tracks.reload} />
              {page.items.length < page.total && (
                <Button
                  onClick={() => {
                    setLimit(limit + PAGE);
                    tracks.reload();
                  }}
                >
                  Show more
                </Button>
              )}
            </>
          )
        }
      </Loaded>
      {asking && (
        <Confirm
          title={`Delete ${title}?`}
          action="Delete"
          onClose={() => {
            setAsking(false);
          }}
          onConfirm={() =>
            void run('delete_playlist', { playlist: playlist.id }).then((done) => {
              if (done) back();
            })
          }
        >
          <p>The playlist is removed from your Sonos system, for every app.</p>
        </Confirm>
      )}
    </div>
  );
}

export function Playlists() {
  const backend = useBackend();
  const { run, say } = useApp();
  const [open, setOpen] = useState<Item | null>(null);
  const playlists = useLoad('playlists', () => backend.call('list_playlists'), ['playlists']);

  if (open) {
    return (
      <Playlist
        key={open.id}
        playlist={open}
        back={() => {
          setOpen(null);
        }}
      />
    );
  }
  return (
    <div className="stack">
      <NameForm
        label="New playlist"
        action="Create"
        onSave={async (title) => {
          const done = await run('create_playlist', { title });
          if (done) say(`Created ${title}.`);
          return done !== null;
        }}
      />
      <Loaded {...playlists}>
        {(items) =>
          items.length === 0 ? (
            <Empty>No playlists yet.</Empty>
          ) : (
            <ul className="list" aria-label="Playlists">
              {items.map((item) => (
                <ItemRow key={item.id} item={item} onOpen={setOpen} keepable />
              ))}
            </ul>
          )
        }
      </Loaded>
    </div>
  );
}
