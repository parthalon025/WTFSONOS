// AI assistants: their limits, and connecting each client with a preview of the change.
import { useState } from 'react';

import { Button, Setting, Switch } from '../components/controls';
import { Code, Confirm, Loaded } from '../components/feedback';
import {
  type AssistantSettings,
  type McpClient,
  type McpClientChange,
  type Settings,
  useBackend,
} from '../contract';
import { useApp, useLoad } from '../state';

function Limits({ limits }: { limits: AssistantSettings }) {
  const { run } = useApp();
  const change = (next: Partial<AssistantSettings>) =>
    run('change_setting', { change: { setting: 'assistant', value: { ...limits, ...next } } });
  return (
    <section className="section" aria-label="Limits">
      <h3>Limits</h3>
      <Setting
        label="Loudest volume an assistant can set"
        value={limits.volumeCap}
        onSet={(volumeCap) => change({ volumeCap })}
      />
      <p className="muted small">
        Assistants cannot pass this or change it. Your own controls are not limited.
      </p>
      <Switch
        label="Let assistants play web addresses"
        checked={limits.allowPlayUrl}
        onChange={(allowPlayUrl) => void change({ allowPlayUrl })}
      />
      <Switch
        label="Let assistants rename rooms and change lights and locks"
        checked={limits.allowRoomSetup}
        onChange={(allowRoomSetup) => void change({ allowRoomSetup })}
      />
    </section>
  );
}

function state(client: McpClient): string {
  if (client.connected) return 'Connected';
  return client.installed ? 'Not connected' : 'Not found on this PC';
}

function Clients() {
  const backend = useBackend();
  const { run, say } = useApp();
  const clients = useLoad('mcp-clients', () => backend.call('list_mcp_clients'));
  const [preview, setPreview] = useState<{ name: string; change: McpClientChange } | null>(null);

  const apply = ({ name, change }: { name: string; change: McpClientChange }) =>
    void run('apply_mcp_client_change', {
      client: change.client,
      connect: change.connect,
      fingerprint: change.fingerprint,
    }).then((done) => {
      if (done) say(change.connect ? `${name} is connected.` : `${name} is disconnected.`);
      clients.reload();
    });

  return (
    <section className="section" aria-label="Assistants on this PC">
      <h3>Assistants on this PC</h3>
      <p className="muted small">
        Connecting adds one entry to the assistant’s settings file. You see the change before it is made.
        Uninstalling removes it.
      </p>
      <Loaded {...clients}>
        {(list) => (
          <ul className="list">
            {list.map((client) => (
              <li key={client.id} className="item">
                <span className="titles">
                  <span className="title">{client.name}</span>
                  <span className="sub">{state(client)}</span>
                </span>
                {(client.installed || client.connected) && (
                  <Button
                    aria-label={`${client.connected ? 'Disconnect' : 'Connect'} ${client.name}`}
                    onClick={() =>
                      void run('preview_mcp_client_change', {
                        client: client.id,
                        connect: !client.connected,
                      }).then((done) => {
                        if (done) setPreview({ name: client.name, change: done.value });
                      })
                    }
                  >
                    {client.connected ? 'Disconnect' : 'Connect'}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </Loaded>
      {preview && (
        <Confirm
          title={`${preview.change.connect ? 'Connect' : 'Disconnect'} ${preview.name}?`}
          action="Make this change"
          onClose={() => {
            setPreview(null);
          }}
          onConfirm={() => {
            apply(preview);
          }}
        >
          {preview.change.files.map((file) => (
            <div key={file.path} className="stack">
              <p className="code">{file.path}</p>
              <span className="label">Before</span>
              <Code label={`${file.path} before`}>{file.before ?? 'The file does not exist yet.'}</Code>
              <span className="label">After</span>
              <Code label={`${file.path} after`}>{file.after}</Code>
            </div>
          ))}
        </Confirm>
      )}
    </section>
  );
}

export function Assistants({ settings }: { settings: Settings }) {
  return (
    <div className="stack">
      <Limits limits={settings.assistant} />
      <Clients />
    </div>
  );
}
