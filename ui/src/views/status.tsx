// What is shown when there are no speakers to control: looking, none found, or control switched off.
import { useState } from 'react';

import { Button, TextField } from '../components/controls';
import { Loading, Notice } from '../components/feedback';
import { useApp } from '../state';

/** Add a speaker by address, for networks that block discovery. */
export function AddSpeaker() {
  const { run, refresh, reloadSettings, say } = useApp();
  const [address, setAddress] = useState('');
  return (
    <form
      className="row end"
      onSubmit={(event) => {
        event.preventDefault();
        void run('add_speaker', { address: address.trim() }).then((done) => {
          if (!done) return;
          setAddress('');
          say('Speaker added.');
          reloadSettings();
          void refresh();
        });
      }}
    >
      <TextField
        label="Speaker address"
        value={address}
        onChange={setAddress}
        placeholder="For example sonos.local"
      />
      <Button type="submit">Add speaker</Button>
    </form>
  );
}

export function Searching() {
  const { firstRun } = useApp();
  return (
    <div className="page">
      <h2>{firstRun ? 'Welcome to WTFSONOS' : 'Looking for your speakers'}</h2>
      <Loading>Looking for speakers on your network…</Loading>
      {firstRun && (
        <p className="muted">
          There is nothing to set up and no account. Your PC and your speakers need to be on the same network.
        </p>
      )}
    </div>
  );
}

export function NoSpeakers() {
  const { problem, refresh, loading } = useApp();
  return (
    <div className="page">
      <h2>No speakers found</h2>
      {problem && problem.kind !== 'noSpeakers' ? (
        <Notice report={problem} />
      ) : (
        <p className="muted">
          Check that this PC is on the same network as your speakers, and that they have power.
        </p>
      )}
      <div className="row">
        <Button tone="primary" disabled={loading} onClick={() => void refresh('discover')}>
          {loading ? 'Searching…' : 'Search again'}
        </Button>
      </div>
      <div className="section">
        <h3>Still not there?</h3>
        <p className="muted small">
          Some networks block the search. Add one speaker by its address and the rest follow.
        </p>
        <AddSpeaker />
      </div>
    </div>
  );
}

export function UpnpOff() {
  const { run, refresh, loading } = useApp();
  return (
    <div className="page" role="alert">
      <h2>UPnP is switched off</h2>
      <p>Your Sonos system is blocking control from this PC. To switch it back on:</p>
      <div className="stack">
        <ol className="steps">
          <li>Open the Sonos app on your phone.</li>
          <li>Go to Settings, then Privacy &amp; Security.</li>
          <li>Open Connection Security and turn on UPnP.</li>
        </ol>
        <div className="row">
          <Button tone="primary" disabled={loading} onClick={() => void refresh()}>
            Try again
          </Button>
          <Button onClick={() => void run('open_external_page', { page: 'connectionSecurityHelp' })}>
            Open Sonos help
          </Button>
        </div>
      </div>
    </div>
  );
}
