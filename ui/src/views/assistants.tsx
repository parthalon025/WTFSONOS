// AI assistants: their limits, and connecting each client with a preview of the change.
import { useState } from 'react';

import { Button, Setting, Switch } from '../components/controls';
import { Code, Confirm, Loaded } from '../components/feedback';
import {
  type AssistantSettings,
  type McpClient,
  type McpClientChange,
  type McpServer,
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

const SONOS_URL = 'https://mcp.ws.sonos.com/mcp';

/** What a person must know before an assistant uses the official Sonos server. */
function SonosFacts() {
  return (
    <ul className="bullets small">
      <li>It needs a Sonos sign-in. The assistant asks for it and keeps it: WTFSONOS never sees it.</li>
      <li>It goes through the Sonos cloud, not only your own network.</li>
      <li>It does not follow the volume limit above.</li>
    </ul>
  );
}

const SERVERS: Record<McpServer, { name: string; uses: (client: McpClient) => boolean }> = {
  wtfsonos: { name: 'WTFSONOS', uses: (client) => client.connected },
  sonos: { name: 'Sonos 27mcp', uses: (client) => client.sonosConnected },
};

function state(client: McpClient, server: McpServer): string {
  if (SERVERS[server].uses(client)) return 'Connected';
  if (!client.installed) return 'Not found on this PC';
  return server === 'sonos' && !client.sonosByFile ? 'Added in your Claude account' : 'Not connected';
}

/** Claude Desktop keeps servers on the web in the account, where this app cannot add them. */
function AccountSteps({ client }: { client: McpClient }) {
  const { run } = useApp();
  return (
    <div className="stack">
      <ol className="steps small">
        <li>Open the connectors page and choose Add custom connector.</li>
        <li>Call it Sonos and give it this address:</li>
      </ol>
      <Code label="Address of Sonos 27mcp">{SONOS_URL}</Code>
      <div className="row">
        <Button onClick={() => void run('open_external_page', { page: 'claudeConnectors' })}>
          Open connectors for {client.name}
        </Button>
      </div>
    </div>
  );
}

/** One server, and a button for each assistant that can use it. */
function Clients({
  server,
  clients,
  reload,
}: {
  server: McpServer;
  clients: McpClient[];
  reload: () => void;
}) {
  const { run, say } = useApp();
  const [preview, setPreview] = useState<{ name: string; change: McpClientChange } | null>(null);
  const { name: serverName, uses } = SERVERS[server];

  const apply = ({ name, change }: { name: string; change: McpClientChange }) =>
    void run('apply_mcp_client_change', {
      client: change.client,
      server,
      connect: change.connect,
      fingerprint: change.fingerprint,
    }).then((done) => {
      if (done) say(`${name} is ${change.connect ? 'connected to' : 'disconnected from'} ${serverName}.`);
      reload();
    });

  return (
    <>
      <ul className="list" aria-label={`Assistants for ${serverName}`}>
        {clients.map((client) => {
          const connected = uses(client);
          const byAccount = server === 'sonos' && !client.sonosByFile;
          return (
            <li key={client.id}>
              <div className="item">
                <span className="titles">
                  <span className="title">{client.name}</span>
                  <span className="sub">{state(client, server)}</span>
                </span>
                {(client.installed || connected) && !byAccount && (
                  <Button
                    aria-label={`${connected ? 'Disconnect' : 'Connect'} ${client.name} ${connected ? 'from' : 'to'} ${serverName}`}
                    onClick={() =>
                      void run('preview_mcp_client_change', {
                        client: client.id,
                        server,
                        connect: !connected,
                      }).then((done) => {
                        if (done) setPreview({ name: client.name, change: done.value });
                      })
                    }
                  >
                    {connected ? 'Disconnect' : 'Connect'}
                  </Button>
                )}
              </div>
              {byAccount && client.installed && <AccountSteps client={client} />}
            </li>
          );
        })}
      </ul>
      {preview && (
        <Confirm
          title={`${preview.change.connect ? 'Connect' : 'Disconnect'} ${preview.name} ${preview.change.connect ? 'to' : 'from'} ${serverName}?`}
          action="Make this change"
          onClose={() => {
            setPreview(null);
          }}
          onConfirm={() => {
            apply(preview);
          }}
        >
          {server === 'sonos' && preview.change.connect && <SonosFacts />}
          {preview.change.files.map((file) => (
            <div key={file.path} className="stack">
              <p className="code">{file.path}</p>
              {file.newFile && <p className="muted small">This file is new.</p>}
              {file.entries.map((entry) => (
                <div key={`${entry.place}/${entry.text}/${String(entry.added)}`} className="stack">
                  <p className="small">
                    {entry.added ? 'Added to' : 'Removed from'} {entry.place}:
                  </p>
                  <Code label={`${entry.added ? 'Added to' : 'Removed from'} ${entry.place}`}>
                    {entry.text}
                  </Code>
                </div>
              ))}
            </div>
          ))}
          <p className="muted small">Nothing else in the file changes.</p>
        </Confirm>
      )}
    </>
  );
}

function Connections() {
  const backend = useBackend();
  const clients = useLoad('mcp-clients', () => backend.call('list_mcp_clients'));
  return (
    <Loaded {...clients}>
      {(list) => (
        <>
          <section className="section" aria-label="WTFSONOS on this PC">
            <h3>WTFSONOS on this PC</h3>
            <p className="muted small">
              Lets an assistant use what this app can do, on your own network. Connecting adds one entry to
              the assistant’s settings file. You see it before it is made. Uninstalling removes it.
            </p>
            <Clients server="wtfsonos" clients={list} reload={clients.reload} />
          </section>
          <section className="section" aria-label="Sonos 27mcp">
            <h3>Sonos 27mcp, from Sonos</h3>
            <p className="muted small">
              The official Sonos connection. With it an assistant can also find and play music from your
              streaming services. Use it alone or together with WTFSONOS. Before you connect:
            </p>
            <SonosFacts />
            <Clients server="sonos" clients={list} reload={clients.reload} />
          </section>
        </>
      )}
    </Loaded>
  );
}

export function Assistants({ settings }: { settings: Settings }) {
  return (
    <div className="stack">
      <Limits limits={settings.assistant} />
      <Connections />
    </div>
  );
}
