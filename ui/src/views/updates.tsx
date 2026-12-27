// Settings, Updates: the switch, and what is known about a newer version.
import { useEffect, useState } from 'react';

import { Button, Switch } from '../components/controls';
import { type Settings, type UpdateState, type UpdateStatus, useBackend } from '../contract';
import { useApp, useLoad } from '../state';

function words(state: UpdateState): string {
  switch (state.kind) {
    case 'off':
      return 'WTFSONOS does not look for new versions.';
    case 'unknown':
      return 'Not checked yet.';
    case 'current':
      return 'You have the newest version.';
    case 'waiting':
      return `Version ${state.version} installs itself when WTFSONOS is idle: no open window, no PC sound playing and no assistant connected.`;
    case 'installing':
      return `Version ${state.version} is being installed. WTFSONOS starts again by itself.`;
    case 'available':
      return `Version ${state.version} is available. Install it yourself to use it.`;
  }
}

export function Updates({ settings }: { settings: Settings }) {
  const backend = useBackend();
  const { run } = useApp();
  const loaded = useLoad('update-status', () => backend.call('get_update_status'));
  const [latest, setLatest] = useState<UpdateStatus | null>(null);
  useEffect(() => backend.on('update-changed', setLatest), [backend]);
  const status = latest ?? loaded.data;
  const on = settings.automaticUpdates;
  return (
    <section className="section" aria-label="Updates">
      <h3>Updates</h3>
      <Switch
        label="Update WTFSONOS automatically"
        checked={on}
        onChange={(value) => {
          void run('change_setting', { change: { setting: 'automaticUpdates', value } });
        }}
      />
      <p className="muted small">
        Once a day, WTFSONOS asks GitHub for the newest version. Your settings stay. When this is off, it asks
        nothing.
      </p>
      <p role="status">{on ? status && words(status.state) : words({ kind: 'off' })}</p>
      {on && status?.problem && <p className="small">{status.problem}</p>}
      {on && status?.state.kind === 'available' && (
        <div className="row">
          <Button onClick={() => void run('open_external_page', { page: 'newestRelease' })}>
            Open the download page
          </Button>
        </div>
      )}
    </section>
  );
}
