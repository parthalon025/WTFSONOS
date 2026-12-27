// The queue of the chosen group: jump, reorder, remove, clear and save.
import { useEffect, useRef, useState } from 'react';

import { Button, Check, IconButton, TextField, useRowFocus } from '../components/controls';
import { Confirm, Empty, Loaded, Notice } from '../components/feedback';
import { useAddFavorite } from '../components/ItemList';
import {
  type CommandName,
  type Commands,
  type Group,
  type ItemPage,
  type SavedQueue,
  type System,
  useBackend,
} from '../contract';
import { duration, groupName, rowKeys } from '../format';
import { useApp, useLoad } from '../state';

const PAGE = 100;

function Tracks({ group, page, reload }: { group: Group; page: ItemPage; reload: () => void }) {
  const { run } = useApp();
  const room = group.coordinator;
  const { updateId, items } = page;
  // Ticks name places in the list, so they end with it.
  const [marks, setMarks] = useState<{ of: number; indexes: number[] }>({ of: updateId, indexes: [] });
  const ticked = marks.of === updateId ? marks.indexes : [];
  const setTicked = (indexes: number[]) => {
    setMarks({ of: updateId, indexes });
  };
  const { list, focusAfter } = useRowFocus<HTMLOListElement>(updateId);
  const keys = rowKeys(items);
  const current = group.playback.source.kind === 'queue' ? group.playback.queuePosition : null;
  const addFavorite = useAddFavorite();

  /** An edit of a changed list is refused: read the list again. */
  const edit = async <K extends CommandName>(
    command: K,
    args: Commands[K]['args'],
    focus: { index: number; action: string },
  ) => {
    focusAfter({ row: focus.index - page.offset, action: focus.action });
    const done = await run<CommandName>(command, args);
    if (done) return;
    focusAfter(null);
    setTicked([]);
    reload();
  };

  const move = (start: number, by: 1 | -1) =>
    void edit(
      'move_in_queue',
      { room, start, count: 1, insertBefore: by > 0 ? start + 2 : start - 1, updateId },
      { index: start + by, action: by > 0 ? 'down' : 'up' },
    );

  return (
    <>
      {ticked.length > 0 && (
        <div className="row">
          <span className="grow muted small">{ticked.length} selected</span>
          <Button
            onClick={() =>
              void edit(
                'remove_from_queue',
                { room, indexes: ticked, updateId },
                { index: Math.min(...ticked), action: 'remove' },
              )
            }
          >
            Remove selected
          </Button>
        </div>
      )}
      <ol className="list" aria-label="Queue" ref={list}>
        {items.map((item, i) => {
          const index = page.offset + i;
          const playing = current === index + 1;
          return (
            <li key={keys[i]} className="item" aria-current={playing ? 'true' : undefined}>
              <Check
                label={<span className="visually-hidden">Select {item.title}</span>}
                checked={ticked.includes(index)}
                onChange={(checked) => {
                  setTicked(checked ? [...ticked, index] : ticked.filter((each) => each !== index));
                }}
              />
              <button
                type="button"
                className="titles"
                onClick={() =>
                  void run('play_queue_position', { room, index, updateId }).then((done) => {
                    if (!done) reload();
                  })
                }
              >
                <span className="title">{item.title}</span>
                <span className="sub">
                  {[item.subtitle, item.durationSeconds === null ? null : duration(item.durationSeconds)]
                    .filter(Boolean)
                    .join(' · ')}
                </span>
              </button>
              {item.favoritable && (
                <IconButton
                  label={`Add ${item.title} to favorites`}
                  icon="favorite"
                  onClick={() => {
                    addFavorite(item);
                  }}
                />
              )}
              <IconButton
                label={`Move ${item.title} up`}
                icon="up"
                data-action="up"
                disabled={index === 0}
                onClick={() => {
                  move(index, -1);
                }}
              />
              <IconButton
                label={`Move ${item.title} down`}
                icon="down"
                data-action="down"
                disabled={index === page.total - 1}
                onClick={() => {
                  move(index, 1);
                }}
              />
              <IconButton
                label={`Remove ${item.title}`}
                icon="trash"
                data-action="remove"
                onClick={() =>
                  void edit(
                    'remove_from_queue',
                    { room, indexes: [index], updateId },
                    { index, action: 'remove' },
                  )
                }
              />
            </li>
          );
        })}
      </ol>
    </>
  );
}

/** Real speakers can leave songs out of the playlist. Undefined when they did not. */
function shortSave({ playlist, queued, saved }: SavedQueue): string | undefined {
  if (saved === null) return `Saved ${playlist.title}, but could not check that it holds every song.`;
  if (saved >= queued) return undefined;
  return `Saved ${playlist.title}, but ${queued - saved} of ${queued} songs were left out.`;
}

function QueueOf({ group, system }: { group: Group; system: System }) {
  const backend = useBackend();
  const { run, say, show } = useApp();
  const room = group.coordinator;
  const [limit, setLimit] = useState(PAGE);
  const [clearing, setClearing] = useState(false);
  const [title, setTitle] = useState<string | null>(null);
  const [leftOut, setLeftOut] = useState<string>();
  const queue = useLoad(`queue/${room}`, () => backend.call('get_queue', { room, offset: 0, limit }), [
    'queue',
  ]);
  const total = queue.data?.total ?? 0;
  const name = groupName(group, system.rooms);

  // Removing the last track removes the button that did it.
  const heading = useRef<HTMLHeadingElement>(null);
  const empty = queue.data?.total === 0;
  useEffect(() => {
    if (empty && document.activeElement === document.body) heading.current?.focus();
  }, [empty]);

  return (
    <div className="page">
      <div className="row">
        <div className="grow">
          <h2 ref={heading} tabIndex={-1}>
            Queue
          </h2>
          <p className="muted small">
            {name}
            {queue.data ? ` · ${total} ${total === 1 ? 'track' : 'tracks'}` : ''}
          </p>
        </div>
        {total > 0 && (
          <>
            <Button
              aria-expanded={title !== null}
              onClick={() => {
                setTitle(title === null ? '' : null);
              }}
            >
              Save as playlist
            </Button>
            <Button
              onClick={() => {
                setClearing(true);
              }}
            >
              Clear
            </Button>
          </>
        )}
      </div>
      {title !== null && (
        <form
          className="row end"
          onSubmit={(event) => {
            event.preventDefault();
            void run('save_queue_as_playlist', { room, title: title.trim() }).then((done) => {
              if (!done) return;
              const short = shortSave(done.value);
              setLeftOut(short);
              if (!short) say(`Saved ${done.value.playlist.title}.`);
              setTitle(null);
            });
          }}
        >
          <TextField label="Playlist name" value={title} onChange={setTitle} maxLength={60} />
          <Button type="submit" tone="primary">
            Save
          </Button>
        </form>
      )}
      {leftOut && (
        <Notice
          report={{
            kind: 'speakerError',
            message: leftOut,
            nextStep: 'The queue still has every song. Keep it until you have checked the playlist.',
          }}
        >
          <IconButton
            label="Dismiss"
            icon="close"
            onClick={() => {
              setLeftOut(undefined);
            }}
          />
        </Notice>
      )}
      <Loaded {...queue}>
        {(page) =>
          page.total === 0 ? (
            <div className="blank">
              <Empty>The queue is empty.</Empty>
              <Button
                tone="primary"
                onClick={() => {
                  show('music');
                }}
              >
                Choose music
              </Button>
            </div>
          ) : (
            <>
              <Tracks group={group} page={page} reload={queue.reload} />
              {page.items.length < page.total && (
                <Button
                  onClick={() => {
                    setLimit(limit + PAGE);
                    queue.reload();
                  }}
                >
                  Show more
                </Button>
              )}
            </>
          )
        }
      </Loaded>
      {clearing && (
        <Confirm
          title="Clear the queue?"
          action="Clear"
          onClose={() => {
            setClearing(false);
          }}
          onConfirm={() =>
            void run('clear_queue', { room, updateId: queue.data?.updateId ?? null }).then((done) => {
              if (!done) queue.reload();
            })
          }
        >
          <p>
            All {total} tracks are removed from the queue of {name}.
          </p>
        </Confirm>
      )}
    </div>
  );
}

export function Queue({ system }: { system: System }) {
  const { group } = useApp();
  if (!group) return null;
  return <QueueOf key={group.coordinator} group={group} system={system} />;
}
