// Settings: general choices, rooms, hotkeys, assistants, about and diagnostics.
import { useState } from 'react';

import geistLicense from '../../node_modules/@fontsource-variable/geist/LICENSE?raw';
import geistMonoLicense from '../../node_modules/@fontsource-variable/geist-mono/LICENSE?raw';
import logo from '../../../assets/logo/logo.webp';
import { Button, Segments, Select, Switch } from '../components/controls';
import { Code, Confirm, Empty, Loaded, Loading } from '../components/feedback';
import {
  type SettingChange,
  type Settings as Values,
  type System,
  type Theme,
  useBackend,
} from '../contract';
import { useApp, useLoad } from '../state';
import { Assistants } from './assistants';
import { Hotkeys } from './hotkeys';
import { RoomSettings } from './roomSettings';
import { Updates } from './updates';

function General({ settings }: { settings: Values }) {
  const { run, show } = useApp();
  const change = (next: SettingChange) => void run('change_setting', { change: next });
  return (
    <div className="stack">
      <Segments<Theme>
        label="Theme"
        value={settings.theme}
        options={[
          ['system', 'Same as Windows'],
          ['light', 'Light'],
          ['dark', 'Dark'],
        ]}
        onChange={(value) => {
          change({ setting: 'theme', value });
        }}
      />
      <Select
        label="One key press or wheel step moves the volume by"
        value={String(settings.volumeStep)}
        options={Array.from({ length: 10 }, (_, i) => [String(i + 1), String(i + 1)] as const)}
        onChange={(value) => {
          change({ setting: 'volumeStep', value: Number(value) });
        }}
      />
      <section className="section" aria-label="Windows">
        <h3>Windows</h3>
        <Switch
          label="Start WTFSONOS when you sign in"
          checked={settings.startAtSignIn}
          onChange={(value) => {
            change({ setting: 'startAtSignIn', value });
          }}
        />
        <Switch
          label="Use the media keys and the Windows media panel"
          checked={settings.mediaKeys}
          onChange={(value) => {
            change({ setting: 'mediaKeys', value });
          }}
        />
        <div className="row">
          <Button
            onClick={() => {
              show('welcome');
            }}
          >
            Show the first steps again
          </Button>
          <Button onClick={() => void run('quit_app')}>Quit WTFSONOS</Button>
        </div>
      </section>
      <Updates settings={settings} />
    </div>
  );
}

function About() {
  const backend = useBackend();
  const { run } = useApp();
  const info = useLoad('app-info', () => backend.call('get_app_info'));
  return (
    <div className="stack">
      <Loaded {...info}>
        {({ version, dataFolder }) => (
          <dl className="facts">
            <dt>Version</dt>
            <dd>{version}</dd>
            <dt>Your data</dt>
            <dd className="code">{dataFolder}</dd>
          </dl>
        )}
      </Loaded>
      <img
        className="logo"
        src={logo}
        alt="WTFS on a theater sign framed by light bulbs, in colored pencil"
      />
      <p>WTFSONOS is unofficial and open source (MIT). It is not affiliated with Sonos, Inc.</p>
      <p className="muted small">It talks to your speakers on your own network. No account, no tracking.</p>
      <div className="row">
        <Button onClick={() => void run('open_external_page', { page: 'projectPage' })}>Project page</Button>
        <Button onClick={() => void run('open_external_page', { page: 'reportProblem' })}>
          Report a problem
        </Button>
      </div>
      <section className="section" aria-label="Fonts">
        <h3>Fonts</h3>
        <p className="muted small">Geist and Geist Mono, under the SIL Open Font License 1.1.</p>
        <details>
          <summary>Geist license</summary>
          <Code label="Geist license">{geistLicense}</Code>
        </details>
        <details>
          <summary>Geist Mono license</summary>
          <Code label="Geist Mono license">{geistMonoLicense}</Code>
        </details>
      </section>
    </div>
  );
}

function Diagnostics() {
  const backend = useBackend();
  const { run, say } = useApp();
  const [repairing, setRepairing] = useState(false);
  const diagnostics = useLoad('diagnostics', () => backend.call('get_diagnostics'));
  return (
    <div className="stack">
      <p className="muted small">These facts stay on this PC. Copy them only if you want to share them.</p>
      <Loaded {...diagnostics}>
        {({ checks, report, log, repairable }) => (
          <>
            {checks.length === 0 ? (
              <Empty>No checks ran.</Empty>
            ) : (
              <ul className="list" aria-label="Checks">
                {checks.map((check) => (
                  <li key={check.name} className="item">
                    <span className="titles">
                      <span className="title">{check.name}</span>
                      <span className="sub">{check.detail}</span>
                    </span>
                    <span className={check.passed ? 'tag' : 'tag accent'}>
                      {check.passed ? 'OK' : 'Problem'}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            {repairable && (
              <div className="row">
                <Button
                  onClick={() => {
                    setRepairing(true);
                  }}
                >
                  Repair saved data
                </Button>
              </div>
            )}
            <Code label="Report">{report}</Code>
            <div className="row">
              <Button
                tone="primary"
                onClick={() =>
                  void navigator.clipboard.writeText(report).then(
                    () => {
                      say('Report copied.');
                    },
                    () => {
                      say('Windows did not allow copying. Select the text and press Ctrl+C.');
                    },
                  )
                }
              >
                Copy report
              </Button>
              <Button onClick={diagnostics.reload}>Check again</Button>
            </div>
            <section className="section" aria-label="Recent problems">
              <h3>Recent problems</h3>
              {log.length === 0 ? (
                <Empty>Nothing went wrong lately.</Empty>
              ) : (
                <>
                  <p className="muted small">
                    These lines can name your rooms. They are not part of the report.
                  </p>
                  <Code label="Log">{log.join('\n')}</Code>
                </>
              )}
            </section>
            {repairing && (
              <Confirm
                title="Repair saved data?"
                action="Repair"
                onClose={() => {
                  setRepairing(false);
                }}
                onConfirm={() =>
                  void run('repair_saved_data').then((done) => {
                    if (done) say('The damaged data starts again from its defaults.');
                    diagnostics.reload();
                  })
                }
              >
                <p>
                  Only the files that cannot be read start again from their defaults. The damaged ones stay
                  beside them, in the folder shown under About.
                </p>
              </Confirm>
            )}
          </>
        )}
      </Loaded>
    </div>
  );
}

const TABS = [
  ['general', 'General'],
  ['rooms', 'Rooms'],
  ['hotkeys', 'Hotkeys'],
  ['assistants', 'Assistants'],
  ['about', 'About'],
  ['diagnostics', 'Diagnostics'],
] as const;

export function Settings({ system }: { system: System | null }) {
  const { settings } = useApp();
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('general');
  return (
    <div className="page">
      <h2>Settings</h2>
      <nav className="tabs" aria-label="Settings sections">
        {TABS.map(([id, label]) => (
          <button
            key={id}
            type="button"
            aria-current={id === tab ? 'page' : undefined}
            onClick={() => {
              setTab(id);
            }}
          >
            {label}
          </button>
        ))}
      </nav>
      {tab === 'about' ? (
        <About />
      ) : tab === 'diagnostics' ? (
        <Diagnostics />
      ) : !settings || (tab === 'rooms' && !system) ? (
        <Loading />
      ) : tab === 'general' ? (
        <General settings={settings} />
      ) : tab === 'rooms' ? (
        system && <RoomSettings system={system} settings={settings} />
      ) : tab === 'hotkeys' ? (
        <Hotkeys settings={settings} />
      ) : (
        <Assistants settings={settings} />
      )}
    </div>
  );
}
