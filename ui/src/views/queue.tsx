// The queue of the chosen group: jump, reorder, remove, clear and save.
import { useState } from 'react';

import { Button, Check, IconButton, TextField } from '../components/controls';
import { Confirm, Empty, Loaded } from '../components/feedback';
import {
  type CommandName,
  type Commands,
  type Group,
  type ItemPage,
  type System,
  useBackend,
} from '../contract';
import { duration, groupName } from '../format';
import { useApp, useLoad } from '../state';

const PAGE = 100;

function Tracks({ group, page, reload }: { group: Group; page: ItemPage; reload: () => void }) {
  const { run } = useApp();
  const [ticked, setTicked] = useState<number[]>([]);
  const room = group.coordinator;
  const { updateId, items } = page;
  const current = group.playback.source.kind === 'queue' ? group.playback.queuePosition : null;

  /** An edit of a changed list is refused: read the list again. */
  const edit = async <K extends CommandName>(command: K, args: Commands[K]['args']) => {
    const done = await run<CommandName>(command, args);
    setTicked([]);
    if (!done) reload();
  };

  const move = (start: number, insertBefore: number) =>
    void edit('move_in_queue', { room, start, count: 1, insertBefore, updateId });

  return (
    <>
      {ticked.length > 0 && (
        <div className="row">
          <span className="grow muted small">{ticked.length} selected</span>
          <Button onClick={() => void edit('remove_from_queue', { room, indexes: ticked, updateId })}>
            Remove selected
          </Button>
        </div>
      )}
      <ol className="list" aria-label="Queue">
        {items.map((item, i) => {
          const index = page.offset + i;
          const playing = current === index + 1;
          return (
            <li key={`${item.id}/${index}`} className="item" aria-current={playing ? 'true' : undefined}>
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
                onClick={() => void run('play_queue_position', { room, index })}
              >
                <span className="title">{item.title}</span>
                <span className="sub">
                  {[item.subtitle, item.durationSeconds === null ? null : duration(item.durationSeconds)]
                    .filter(Boolean)
                    .join(' · ')}
                </span>
              </button>
              <IconButton
                label={`Move ${item.title} up`}
                icon="up"
                disabled={index === 0}
                onClick={() => {
                  move(index, index - 1);
                }}
              />
              <IconButton
                label={`Move ${item.title} down`}
                icon="down"
                disabled={index === page.total - 1}
                onClick={() => {
                  move(index, index + 2);
                }}
              />
              <IconButton
                label={`Remove ${item.title}`}
                icon="trash"
                onClick={() => void edit('remove_from_queue', { room, indexes: [index], updateId })}
              />
            </li>
          );
        })}
      </ol>
    </>
  );
}

function QueueOf({ group, system }: { group: Group; system: System }) {
  const backend = useBackend();
  const { run, say, show } = useApp();
  const room = group.coordinator;
  const [limit, setLimit] = useState(PAGE);
  const [clearing, setClearing] = useState(false);
  const [title, setTitle] = useState<string | null>(null);
  const queue = useLoad(`queue/${room}`, () => backend.call('get_queue', { room, offset: 0, limit }), [
    'queue',
  ]);
  const total = queue.data?.total ?? 0;
  const name = groupName(group, system.rooms);

  return (
    <div className="page">
      <div className="row">
        <div className="grow">
          <h2>Queue</h2>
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
              say(`Saved ${done.value.title}.`);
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
              <Tracks key={page.updateId} group={group} page={page} reload={queue.reload} />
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
          onConfirm={() => void run('clear_queue', { room })}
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
